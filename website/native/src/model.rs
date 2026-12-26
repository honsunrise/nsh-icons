//! Lazy-loaded icon catalog model, collection-scoped search, universal native
//! animation helpers, and reproducible TSX / Rust / CLI snippets.

use std::sync::{Arc, LazyLock};

use crate::{
    search,
    store::{
        CollectionEntry, CollectionKind, MANIFEST, PackIndex, StoreSignals, cached_index,
        inflate_bytes, inflate_utf8,
    },
};
use nsh_core::{element::ImageSrc, prelude::*};
use nsh_icons_core::{
    CompiledIcon, RenderOptions, Rgb as CoreRgb,
    animation::{
        AnimationSpec, Easing, PlaybackHooks, PlaybackMode, PlaybackOptions, RepeatMode,
        animated_compiled_with_hooks, animated_frames_with_hooks, scrub_compiled_reactive,
        scrub_frames_reactive,
    },
};
use nsh_icons_kubai::{
    IconStyle as KubaiStyle, Rgb as KubaiRgb, Variant as KubaiVariantReal,
    duotone::IconStyle as KubaiDuotoneStyle,
    line::{
        IconStyle as KubaiLineStyle, LineCap as KubaiLineCap, LinePreset as KubaiLinePreset,
        LineShape as KubaiLineShape, Variant as KubaiLineVariantReal,
    },
};

/// The repository the site documents.
pub const REPOSITORY: &str = "https://github.com/honsunrise/nsh-icons";

/// Official Native Shell homepage linked from the sidebar credit.
pub const NSH_WEBSITE: &str = "https://nsh.dev";

/// The repository revision this artifact was built from, when CI supplies it.
pub const REPOSITORY_COMMIT: &str = match option_env!("GITHUB_SHA") {
    Some(commit) => commit,
    None => "main",
};

/// Documentation URL for the repository-wide icon licensing policy.
pub const LICENSE_POLICY_URL: &str =
    "https://github.com/honsunrise/nsh-icons/blob/main/collections/README.md";

/// A lightweight handle into [`MANIFEST`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Library(pub u16);

/// Curated list of actively maintained, permissive icon sets highlighted at the
/// top of the gallery sidebar, starting with the Kubai family.
pub const RECOMMENDED_KEYS: &[&str] = &[
    "kubai",
    "kubai-duotone",
    "kubai-line",
    "lucide",
    "lucide-animated",
    "tabler",
    "ph",
    "heroicons",
    "ri",
    "mingcute",
    "material-symbols",
    "fluent",
];

impl Library {
    /// Looks up a collection by its stable manifest key (e.g. `"lucide"`, `"kubai"`).
    pub fn by_key(key: &str) -> Option<Self> {
        MANIFEST
            .iter()
            .position(|entry| entry.key == key)
            .map(|i| Self(i as u16))
    }

    /// Default opening collection shown on first launch (first Recommended set, falling back to index 0).
    pub fn default_library() -> Self {
        static DEFAULT: LazyLock<Library> = LazyLock::new(|| {
            RECOMMENDED_KEYS
                .first()
                .and_then(|key| Library::by_key(key))
                .unwrap_or(Library(0))
        });
        *DEFAULT
    }

    /// Every collection in alphabetical manifest order.
    pub fn all() -> impl Iterator<Item = Library> {
        (0..MANIFEST.len()).map(|i| Library(i as u16))
    }

    /// Whether this collection belongs to the curated Recommended sidebar section.
    pub fn is_recommended(self) -> bool {
        RECOMMENDED_KEYS.contains(&self.key())
    }

    /// All collections in sidebar browse order: curated recommended sets first
    /// (in [`RECOMMENDED_KEYS`] order), followed by all remaining sets alphabetically.
    pub fn browse_order() -> &'static [Library] {
        static ORDER: LazyLock<Vec<Library>> = LazyLock::new(|| {
            let mut ordered = Vec::with_capacity(MANIFEST.len());
            for &key in RECOMMENDED_KEYS {
                if let Some(lib) = Library::by_key(key) {
                    ordered.push(lib);
                }
            }
            for lib in Library::all() {
                if !lib.is_recommended() {
                    ordered.push(lib);
                }
            }
            ordered
        });
        ORDER.as_slice()
    }

    pub fn entry(self) -> &'static CollectionEntry {
        &MANIFEST[self.0 as usize]
    }

    pub fn kind(self) -> CollectionKind {
        self.entry().kind
    }

    pub fn is_animated_set(self) -> bool {
        self.entry().animated_count > 0
    }

    pub fn supports_stroke_width(self) -> bool {
        self.kind() == CollectionKind::KubaiLine || self.key() == "lucide"
    }

    pub fn name(self) -> &'static str {
        self.entry().name.as_str()
    }

    pub fn crate_name(self) -> &'static str {
        self.entry().crate_name.as_str()
    }

    pub fn key(self) -> &'static str {
        self.entry().key.as_str()
    }

    pub fn count(self) -> usize {
        self.entry().count
    }

    pub fn animated_count(self) -> usize {
        self.entry().animated_count
    }

    pub fn indexed(self) -> bool {
        cached_index(self.0).is_some()
    }

    pub fn index(self) -> Option<Arc<PackIndex>> {
        cached_index(self.0)
    }

    pub fn categories(self) -> Vec<String> {
        self.index()
            .map(|idx| idx.sorted_categories.clone())
            .unwrap_or_default()
    }

    pub fn opening_icon(self) -> Option<Item> {
        let idx = self.index()?;
        let icon_idx = idx.opening_index?;
        Some(Item {
            library: self,
            index: icon_idx,
        })
    }

    pub fn install_command(self) -> String {
        format!("nsh add {}", self.crate_name())
    }

    pub fn license_summary(self) -> &'static str {
        self.entry().license.as_str()
    }

    pub fn license_badge(self) -> &'static str {
        short_license_str(self.license_summary())
    }

    pub fn license_tier(self) -> LicenseTier {
        license_tier_for(self.license_summary())
    }

    pub fn license_key(self) -> &'static str {
        self.entry().license_key.as_str()
    }

    pub fn upstream_source(self) -> &'static str {
        self.entry().source.as_str()
    }

    pub fn upstream_source_label(self) -> String {
        format_upstream_label(self.upstream_source())
    }

    pub fn version(self) -> &'static str {
        self.entry().version.as_str()
    }
}

pub fn format_upstream_label(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let without_www = without_scheme
        .strip_prefix("www.")
        .unwrap_or(without_scheme);
    if let Some(repo) = without_www.strip_prefix("github.com/")
        && !repo.is_empty()
    {
        return repo.to_owned();
    }
    without_www.to_owned()
}

/// Practical developer-facing license classification for browsing and filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LicenseTier {
    Permissive,
    Attribution,
    Copyleft,
    Restricted,
}

impl LicenseTier {
    pub const ALL: [LicenseTier; 4] = [
        LicenseTier::Permissive,
        LicenseTier::Attribution,
        LicenseTier::Copyleft,
        LicenseTier::Restricted,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            LicenseTier::Permissive => "permissive",
            LicenseTier::Attribution => "attribution",
            LicenseTier::Copyleft => "copyleft",
            LicenseTier::Restricted => "restricted",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tier| tier.id() == id)
    }

    pub const fn label_key(self) -> &'static str {
        match self {
            LicenseTier::Permissive => "license.tier.permissive",
            LicenseTier::Attribution => "license.tier.attribution",
            LicenseTier::Copyleft => "license.tier.copyleft",
            LicenseTier::Restricted => "license.tier.restricted",
        }
    }

    pub const fn summary_key(self) -> &'static str {
        match self {
            LicenseTier::Permissive => "license.tier.permissive_summary",
            LicenseTier::Attribution => "license.tier.attribution_summary",
            LicenseTier::Copyleft => "license.tier.copyleft_summary",
            LicenseTier::Restricted => "license.tier.restricted_summary",
        }
    }

    pub fn localized_label(self) -> String {
        crate::i18n::tr(self.label_key())
    }

    pub fn localized_summary(self) -> String {
        crate::i18n::tr(self.summary_key())
    }
}

/// Sidebar license filter mode (strictly license-scoped; motion filtering is independent).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SetFilter {
    #[default]
    All,
    Tier(LicenseTier),
}

impl SetFilter {
    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Tier(t) => t.id(),
        }
    }

    pub fn from_id(id: &str) -> Self {
        if let Some(tier) = LicenseTier::from_id(id) {
            Self::Tier(tier)
        } else {
            Self::All
        }
    }

    pub fn matches(self, library: Library) -> bool {
        match self {
            Self::All => true,
            Self::Tier(want) => library.license_tier() == want,
        }
    }
}

/// Icon-level animation filter that cleanly separates animated vs static icons
/// even inside mixed publisher sets (e.g. EOS Icons, Line MD, Meteocons, Struq).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MotionFilter {
    #[default]
    All,
    Animated,
    Static,
}

impl MotionFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Animated, Self::Static];

    pub const fn label_key(self) -> &'static str {
        match self {
            Self::All => "motion.all",
            Self::Animated => "motion.animated",
            Self::Static => "motion.static",
        }
    }

    pub fn localized_label(self) -> String {
        crate::i18n::tr(self.label_key())
    }

    pub const fn matches_flag(self, is_animated: bool) -> bool {
        match self {
            Self::All => true,
            Self::Animated => is_animated,
            Self::Static => !is_animated,
        }
    }

    pub fn matches_library(self, library: Library) -> bool {
        match self {
            Self::All => true,
            Self::Animated => library.animated_count() > 0,
            Self::Static => library.count() > library.animated_count(),
        }
    }

    pub fn library_count(self, library: Library) -> usize {
        match self {
            Self::All => library.count(),
            Self::Animated => library.animated_count(),
            Self::Static => library.count().saturating_sub(library.animated_count()),
        }
    }
}

/// Structured 4-signal permission summary derived from a license expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LicenseFacts {
    pub commercial: bool,
    pub editable: bool,
    pub copyleft: bool,
    pub attribution: bool,
}

pub fn short_license_str(license: &str) -> &str {
    if license.len() > 48 {
        "Mixed (per-icon)"
    } else {
        license
    }
}

pub fn license_tier_for(license: &str) -> LicenseTier {
    if license.len() > 48 || license_has_token(license, "NC") || license_has_token(license, "ND") {
        LicenseTier::Restricted
    } else if gpl_family(license)
        || license_has_token(license, "SA")
        || license_has_token(license, "MPL")
    {
        LicenseTier::Copyleft
    } else if license_has_token(license, "BY") {
        LicenseTier::Attribution
    } else {
        LicenseTier::Permissive
    }
}

pub fn license_facts(license: &str) -> LicenseFacts {
    let commercial = !license_has_token(license, "NC");
    let editable = !license_has_token(license, "ND");
    let copyleft = gpl_family(license)
        || license_has_token(license, "SA")
        || license_has_token(license, "MPL");
    let trimmed = license.trim();
    let attribution =
        !(trimmed.eq_ignore_ascii_case("CC0-1.0") || trimmed.eq_ignore_ascii_case("Unlicense"));
    LicenseFacts {
        commercial,
        editable,
        copyleft,
        attribution,
    }
}

pub fn tier_counts() -> [(LicenseTier, usize); 4] {
    static COUNTS: LazyLock<[(LicenseTier, usize); 4]> = LazyLock::new(|| {
        let mut counts = [0_usize; 4];
        for library in Library::all() {
            let slot = match library.license_tier() {
                LicenseTier::Permissive => 0,
                LicenseTier::Attribution => 1,
                LicenseTier::Copyleft => 2,
                LicenseTier::Restricted => 3,
            };
            counts[slot] += 1;
        }
        [
            (LicenseTier::Permissive, counts[0]),
            (LicenseTier::Attribution, counts[1]),
            (LicenseTier::Copyleft, counts[2]),
            (LicenseTier::Restricted, counts[3]),
        ]
    });
    *COUNTS
}

#[cfg(test)]
pub fn animated_set_count() -> usize {
    static COUNT: LazyLock<usize> =
        LazyLock::new(|| Library::all().filter(|l| l.is_animated_set()).count());
    *COUNT
}

pub fn total_set_count() -> usize {
    MANIFEST.len()
}

pub fn total_icon_count() -> usize {
    static TOTAL: LazyLock<usize> = LazyLock::new(|| MANIFEST.iter().map(|c| c.count).sum());
    *TOTAL
}

/// Compact handle to one icon in any shipped library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    pub library: Library,
    pub index: u32,
}

fn inflate_kubai_json_cached(
    library_id: u16,
    index: u32,
    raw_slice: &[u8],
) -> Option<std::rc::Rc<str>> {
    use std::{cell::RefCell, collections::HashMap, rc::Rc};

    const CAP: usize = 256;
    const EVICT: usize = 64;
    const MAX_ENTRY_BYTES: usize = 256 * 1024;
    const MAX_TOTAL_BYTES: usize = 8 * 1024 * 1024;

    struct State {
        entries: HashMap<(u16, u32), (Rc<str>, u64, usize)>,
        tick: u64,
        total_bytes: usize,
    }

    thread_local! {
        static CACHE: RefCell<State> = RefCell::new(State {
            entries: HashMap::new(),
            tick: 0,
            total_bytes: 0,
        });
    }

    let key = (library_id, index);
    if let Some(hit) = CACHE.with(|cell| {
        let mut g = cell.borrow_mut();
        g.tick = g.tick.wrapping_add(1);
        let tick = g.tick;
        g.entries.get_mut(&key).map(|entry| {
            entry.1 = tick;
            Rc::clone(&entry.0)
        })
    }) {
        return Some(hit);
    }

    let text = inflate_utf8(raw_slice).ok()?;
    let bytes = text.len();
    let rc = Rc::<str>::from(text);
    if bytes <= MAX_ENTRY_BYTES {
        CACHE.with(|cell| {
            let mut g = cell.borrow_mut();
            if let Some((_, _, old_b)) = g.entries.remove(&key) {
                g.total_bytes = g.total_bytes.saturating_sub(old_b);
            }
            if g.entries.len() >= CAP || g.total_bytes.saturating_add(bytes) > MAX_TOTAL_BYTES {
                let mut order: Vec<(u64, (u16, u32))> =
                    g.entries.iter().map(|(&k, (_, ts, _))| (*ts, k)).collect();
                order.sort_unstable_by_key(|(ts, _)| *ts);
                let cap_target = if g.entries.len() >= CAP { EVICT } else { 0 };
                let mut evicted = 0usize;
                for &(_, k) in &order {
                    let over_cap = evicted < cap_target;
                    let over_bytes = g.total_bytes.saturating_add(bytes) > MAX_TOTAL_BYTES;
                    if !over_cap && !over_bytes {
                        break;
                    }
                    if let Some((_, _, b)) = g.entries.remove(&k) {
                        g.total_bytes = g.total_bytes.saturating_sub(b);
                        evicted += 1;
                    }
                }
            }
            g.tick = g.tick.wrapping_add(1);
            let tick = g.tick;
            g.total_bytes = g.total_bytes.saturating_add(bytes);
            g.entries.insert(key, (Rc::clone(&rc), tick, bytes));
        });
    }
    Some(rc)
}

impl Item {
    pub const fn library(self) -> Library {
        self.library
    }

    pub fn name(self) -> String {
        self.library
            .index()
            .map(|idx| idx.name(self.index).to_owned())
            .unwrap_or_default()
    }

    pub fn category(self) -> String {
        self.library
            .index()
            .map(|idx| {
                let c = idx.primary_category(self.index);
                if c.is_empty() {
                    "uncategorized".to_owned()
                } else {
                    c.to_owned()
                }
            })
            .unwrap_or_else(|| "uncategorized".to_owned())
    }

    pub fn supports_motion(self) -> bool {
        self.library
            .index()
            .and_then(|idx| idx.records.get(self.index as usize).copied())
            .is_some_and(|r| r.is_animated())
    }

    pub fn chunk_id(self) -> Option<u16> {
        let idx = self.library.index()?;
        Some(idx.records.get(self.index as usize)?.chunk_id)
    }

    pub fn kubai_motion_chunk_id(self) -> Option<u16> {
        if self.library.kind() != CollectionKind::KubaiLayered {
            return None;
        }
        let idx = self.library.index()?;
        Some(idx.motion.get(self.index as usize)?.chunk_id)
    }

    pub fn is_static_ready(self, store: StoreSignals) -> bool {
        let Some(idx) = store.get_or_fetch_index(self.library.0) else {
            return false;
        };
        let Some(&rec) = idx.records.get(self.index as usize) else {
            return false;
        };
        store
            .get_or_fetch_chunk(self.library.0, rec.chunk_id)
            .is_some()
    }

    pub fn is_preview_ready(self, store: StoreSignals, motion: bool) -> bool {
        let Some(idx) = store.get_or_fetch_index(self.library.0) else {
            return false;
        };
        let Some(&rec) = idx.records.get(self.index as usize) else {
            return false;
        };
        if store
            .get_or_fetch_chunk(self.library.0, rec.chunk_id)
            .is_none()
        {
            return false;
        }
        if motion && rec.is_animated() && self.library.kind() == CollectionKind::KubaiLayered {
            let Some(&mref) = idx.motion.get(self.index as usize) else {
                return false;
            };
            return store
                .get_or_fetch_motion_chunk(self.library.0, mref.chunk_id)
                .is_some();
        }
        true
    }

    /// Returns `(static_svg, supports_color)` once the icon's payload chunk is resident.
    /// Triggers an async chunk fetch and returns `None` while the chunk is still loading.
    pub fn render_static(self, store: StoreSignals, style: PreviewStyle) -> Option<(String, bool)> {
        let idx = store.get_or_fetch_index(self.library.0)?;
        let rec = *idx.records.get(self.index as usize)?;
        let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
        let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];

        match self.library.kind() {
            CollectionKind::KubaiLayered => {
                let kubai_style = style.kubai_style();
                let svg = nsh_icons_kubai::render_layered_template(
                    raw_slice,
                    kubai_style,
                    idx.tone(self.index),
                );
                Some((svg, true))
            }
            CollectionKind::KubaiDuotone => {
                let json = inflate_kubai_json_cached(self.library.0, self.index, raw_slice)?;
                let duotone_style = style.kubai_duotone_style();
                let svg = nsh_icons_kubai::duotone::render_record_json(
                    &json,
                    duotone_style,
                    idx.tone(self.index),
                );
                Some((svg, true))
            }
            CollectionKind::KubaiLine => {
                let json = inflate_kubai_json_cached(self.library.0, self.index, raw_slice)?;
                let line_style = style.kubai_line_style();
                let svg = nsh_icons_kubai::line::render_record_json(
                    &json,
                    line_style,
                    idx.tone(self.index),
                );
                Some((svg, true))
            }
            CollectionKind::Publisher => {
                let bytes = inflate_bytes(raw_slice).ok()?;
                let compiled = CompiledIcon::decode(&bytes).ok()?;
                let allows_color =
                    compiled.supports_color() && !license_has_token(license_expression(self), "ND");
                let color = match (allows_color, style.ink) {
                    (true, Some([r, g, b])) => Some(CoreRgb::new(r, g, b)),
                    _ => None,
                };
                let stroke_width = if self.library.supports_stroke_width()
                    && (style.stroke_width - 2.0).abs() > 0.005
                {
                    Some(normalize_stroke_width(style.stroke_width))
                } else {
                    None
                };
                let final_svg = nsh_icons_core::emit_compiled_svg(
                    &compiled,
                    RenderOptions {
                        time_ms: None,
                        time_secs: None,
                        color,
                        stroke_width,
                        apply_bleed: false,
                        white_tint_mask: false,
                    },
                );
                Some((final_svg, allows_color))
            }
        }
    }

    /// Returns true when a publisher icon's compiled `NI01` metadata marks it as white-only
    /// fixed paint (needing a dark preview swatch).
    pub fn is_white_only(self, store: StoreSignals) -> bool {
        if self.library.kind() != CollectionKind::Publisher {
            return false;
        }
        let Some(idx) = store.get_or_fetch_index(self.library.0) else {
            return false;
        };
        let Some(&rec) = idx.records.get(self.index as usize) else {
            return false;
        };
        let Some(chunk) = store.get_or_fetch_chunk(self.library.0, rec.chunk_id) else {
            return false;
        };
        let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
        let Ok(bytes) = inflate_bytes(raw_slice) else {
            return false;
        };
        CompiledIcon::decode(&bytes).is_ok_and(|c| c.is_white_only())
    }

    /// Returns the icon's native animation timing and frame count once its payload chunk is resident.
    pub fn animation_spec(self, store: StoreSignals) -> Option<AnimationSpec> {
        let idx = store.get_or_fetch_index(self.library.0)?;
        let rec = *idx.records.get(self.index as usize)?;
        if !rec.is_animated() {
            return None;
        }
        match self.library.kind() {
            CollectionKind::KubaiLayered => {
                let mref = *idx.motion.get(self.index as usize)?;
                let mchunk = store.get_or_fetch_motion_chunk(self.library.0, mref.chunk_id)?;
                let motion_bytes = &mchunk[mref.off as usize..(mref.off + mref.len) as usize];
                Some(nsh_icons_kubai::layered_motion_spec(motion_bytes))
            }
            CollectionKind::KubaiDuotone => {
                let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
                let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
                let json = inflate_kubai_json_cached(self.library.0, self.index, raw_slice)?;
                let forward_ms = nsh_icons_kubai::duotone::record_duration_ms(&json) as f32;
                Some(AnimationSpec::new(
                    PlaybackMode::Reversible {
                        forward_ms,
                        reverse_ms: nsh_icons_kubai::duotone::RETURN_DURATION_MS as f32,
                        forward_easing: Easing::Linear,
                        reverse_easing: Easing::EaseOutCubic,
                    },
                    61,
                ))
            }
            CollectionKind::KubaiLine => {
                let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
                let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
                let json = inflate_kubai_json_cached(self.library.0, self.index, raw_slice)?;
                let loops = rec.loops();
                let duration_ms =
                    nsh_icons_kubai::line::record_duration_ms(&json, KubaiLineVariantReal::Outline)
                        as f32;
                let mode = if loops {
                    PlaybackMode::Loop { duration_ms }
                } else {
                    PlaybackMode::OneShot {
                        duration_ms,
                        reset_on_end: true,
                    }
                };
                Some(AnimationSpec::new(mode, 61))
            }
            CollectionKind::Publisher => {
                let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
                let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
                let bytes = inflate_bytes(raw_slice).ok()?;
                CompiledIcon::decode(&bytes).ok()?.animation_spec()
            }
        }
    }

    /// Builds a hover-driven animated view with lifecycle [`PlaybackHooks`] so the grid can
    /// keep its static thumbnail visible until the first animated frame decodes and unmount
    /// the player once playback finishes settling back to its static state.
    /// Uses the exact same [`PreviewStyle`] as static thumbnails so hover colors never shift.
    pub fn hover_animated_view(
        self,
        store: StoreSignals,
        style: PreviewStyle,
        active: impl IntoReactive<bool>,
        hooks: PlaybackHooks,
    ) -> Option<View> {
        self.build_animated_view(
            store,
            move || style,
            PlaybackDriver::Active(active.into_reactive(), Some(hooks)),
        )
    }

    /// Builds a scrubbable, timeline-driven animated view for the specimen inspector light table.
    ///
    /// Reads the latest [`PreviewStyle`] lazily on every `bank_rev` update so live color and
    /// stroke-width edits refresh frames in-place without unmounting the player.
    #[allow(clippy::too_many_arguments)]
    pub fn inspector_scrub_view(
        self,
        store: StoreSignals,
        sample_style: impl Fn() -> PreviewStyle + 'static,
        bank_rev: Signal<u64>,
        playing: Signal<bool>,
        current_frame: Signal<usize>,
        playback: impl IntoReactive<PlaybackOptions>,
        play_trigger: impl IntoReactive<u64>,
        hooks: PlaybackHooks,
    ) -> Option<View> {
        self.build_animated_view(
            store,
            sample_style,
            PlaybackDriver::Scrub {
                playing,
                current_frame,
                options: playback.into_reactive(),
                play_trigger: play_trigger.into_reactive(),
                hooks: Some(hooks),
                bank_rev,
            },
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn kubai_line_uses_mask(self, store: StoreSignals, style: PreviewStyle) -> bool {
        if self.library.kind() != CollectionKind::KubaiLine {
            return false;
        }
        let Some(idx) = store.get_or_fetch_index(self.library.0) else {
            return false;
        };
        let Some(&rec) = idx.records.get(self.index as usize) else {
            return false;
        };
        let Some(chunk) = store.get_or_fetch_chunk(self.library.0, rec.chunk_id) else {
            return false;
        };
        let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
        let Some(json) = inflate_kubai_json_cached(self.library.0, self.index, raw_slice) else {
            return false;
        };
        nsh_icons_kubai::line::record_uses_mask_for_style(&json, style.kubai_line_style())
    }

    fn build_animated_view(
        self,
        store: StoreSignals,
        style_src: impl Fn() -> PreviewStyle + 'static,
        driver: PlaybackDriver,
    ) -> Option<View> {
        let idx = store.get_or_fetch_index(self.library.0)?;
        let rec = *idx.records.get(self.index as usize)?;
        if !rec.is_animated() {
            return None;
        }
        let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
        let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
        let initial_style = style_src();

        match self.library.kind() {
            CollectionKind::KubaiLayered => {
                let mref = *idx.motion.get(self.index as usize)?;
                let mchunk = store.get_or_fetch_motion_chunk(self.library.0, mref.chunk_id)?;
                let motion_bytes =
                    mchunk[mref.off as usize..(mref.off + mref.len) as usize].to_vec();
                let kubai_style = initial_style.kubai_style();
                let tone = idx.tone(self.index).map(str::to_owned);
                let rest_svg = nsh_icons_kubai::render_layered_template(
                    raw_slice,
                    kubai_style,
                    tone.as_deref(),
                );
                let raster = nsh_icons_core::needs_raster_supersample(&rest_svg);
                let initial = ImageSrc::svg_markup(&rest_svg);
                let spec = nsh_icons_kubai::layered_motion_spec(&motion_bytes);
                let build = move || {
                    let cur_style = style_src().kubai_style();
                    let motion = nsh_icons_kubai::render_layered_motion(
                        &motion_bytes,
                        cur_style,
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
                Some(driver.drive_frames(initial, raster, spec, build))
            }
            CollectionKind::KubaiDuotone => {
                let json = inflate_kubai_json_cached(self.library.0, self.index, raw_slice)?;
                let duotone_style = initial_style.kubai_duotone_style();
                let tone = idx.tone(self.index).map(str::to_owned);
                let rest_svg = nsh_icons_kubai::duotone::render_record_json(
                    &json,
                    duotone_style,
                    tone.as_deref(),
                );
                let raster = nsh_icons_core::needs_raster_supersample(&rest_svg)
                    || nsh_icons_kubai::duotone::record_uses_mask(&json);
                let initial = ImageSrc::svg_markup(&rest_svg);
                let forward_ms = nsh_icons_kubai::duotone::record_duration_ms(&json) as f32;
                let spec = AnimationSpec::new(
                    PlaybackMode::Reversible {
                        forward_ms,
                        reverse_ms: nsh_icons_kubai::duotone::RETURN_DURATION_MS as f32,
                        forward_easing: Easing::Linear,
                        reverse_easing: Easing::EaseOutCubic,
                    },
                    61,
                );
                let build = move || {
                    let cur_style = style_src().kubai_duotone_style();
                    nsh_icons_kubai::duotone::frames_record_json(&json, cur_style, tone.as_deref())
                        .into_iter()
                        .map(|svg| ImageSrc::svg_markup(&svg))
                        .collect()
                };
                Some(driver.drive_frames(initial, raster, spec, build))
            }
            CollectionKind::KubaiLine => {
                let json = inflate_kubai_json_cached(self.library.0, self.index, raw_slice)?;
                let line_style = initial_style.kubai_line_style();
                let tone = idx.tone(self.index).map(str::to_owned);
                let loops = rec.loops();
                let duration_ms =
                    nsh_icons_kubai::line::record_duration_ms(&json, line_style.variant) as f32;
                let rest_svg =
                    nsh_icons_kubai::line::render_record_json(&json, line_style, tone.as_deref());
                let raster = nsh_icons_core::needs_raster_supersample(&rest_svg)
                    || nsh_icons_kubai::line::record_uses_mask_for_style(&json, line_style);
                let initial = ImageSrc::svg_markup(&rest_svg);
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
                    let cur_style = style_src().kubai_line_style();
                    nsh_icons_kubai::line::frames_record_json(
                        &json,
                        cur_style,
                        tone.as_deref(),
                        loops,
                    )
                    .into_iter()
                    .map(|svg| ImageSrc::svg_markup(&svg))
                    .collect()
                };
                Some(driver.drive_frames(initial, raster, spec, build))
            }
            CollectionKind::Publisher => {
                let bytes = inflate_bytes(raw_slice).ok()?;
                let compiled = CompiledIcon::decode(&bytes).ok()?;
                let allows_color =
                    compiled.supports_color() && !license_has_token(license_expression(self), "ND");
                let supports_stroke = self.library.supports_stroke_width();
                let style_src = std::rc::Rc::new(style_src);
                let style_for_color = style_src.clone();
                let style_for_stroke = style_src;
                let color_fn = move || {
                    if allows_color {
                        style_for_color().ink.map(|[r, g, b]| CoreRgb::new(r, g, b))
                    } else {
                        None
                    }
                };
                let stroke_fn = move || {
                    let sw = style_for_stroke().stroke_width;
                    (supports_stroke && (sw - 2.0).abs() > 0.005)
                        .then(|| normalize_stroke_width(sw))
                };
                Some(driver.drive_compiled(compiled, color_fn, stroke_fn))
            }
        }
    }
}

enum PlaybackDriver {
    Active(Reactive<bool>, Option<PlaybackHooks>),
    Scrub {
        playing: Signal<bool>,
        current_frame: Signal<usize>,
        options: Reactive<PlaybackOptions>,
        play_trigger: Reactive<u64>,
        hooks: Option<PlaybackHooks>,
        bank_rev: Signal<u64>,
    },
}

impl PlaybackDriver {
    fn drive_frames(
        self,
        initial: ImageSrc,
        raster: bool,
        spec: AnimationSpec,
        build: impl Fn() -> Vec<ImageSrc> + 'static,
    ) -> View {
        match self {
            Self::Active(active, hooks) => {
                animated_frames_with_hooks(initial, raster, spec, build, active, hooks)
            }
            Self::Scrub {
                playing,
                current_frame,
                options,
                play_trigger,
                hooks,
                bank_rev,
            } => scrub_frames_reactive(
                initial,
                raster,
                spec,
                build,
                playing,
                current_frame,
                options,
                play_trigger,
                hooks,
                bank_rev,
            ),
        }
    }

    fn drive_compiled(
        self,
        compiled: CompiledIcon,
        color: impl Fn() -> Option<CoreRgb> + 'static,
        stroke_width: impl Fn() -> Option<f32> + 'static,
    ) -> View {
        match self {
            Self::Active(active, hooks) => animated_compiled_with_hooks(
                compiled,
                color(),
                stroke_width(),
                32.0,
                PlaybackOptions::default(),
                active,
                hooks,
            ),
            Self::Scrub {
                playing,
                current_frame,
                options,
                play_trigger,
                hooks,
                bank_rev,
            } => scrub_compiled_reactive(
                compiled,
                color,
                stroke_width,
                64.0,
                playing,
                current_frame,
                options,
                play_trigger,
                hooks,
                Some(bank_rev),
            ),
        }
    }
}

/// Explicit rendering parameters shared identically by static and animated previews.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PreviewStyle {
    pub kubai_accent: Option<[u8; 3]>,
    pub ink: Option<[u8; 3]>,
    pub stroke_width: f32,
    pub variant: KubaiVariant,
    pub line_variant: KubaiLineVariant,
    pub line_shape: KubaiLineShape,
    pub background: [u8; 3],
}

impl PreviewStyle {
    #[cfg(test)]
    pub fn grid(ink: [u8; 3], dark_mode: bool) -> Self {
        Self::grid_with_line(
            ink,
            dark_mode,
            KubaiLineVariant::Outline,
            KubaiLineShape::ROUND,
        )
    }

    pub fn grid_with_line(
        ink: [u8; 3],
        dark_mode: bool,
        line_variant: KubaiLineVariant,
        line_shape: KubaiLineShape,
    ) -> Self {
        Self {
            kubai_accent: None,
            ink: Some(ink),
            stroke_width: 2.0,
            variant: KubaiVariant::Color,
            line_variant,
            line_shape,
            background: if dark_mode {
                [0x11, 0x11, 0x14]
            } else {
                [0xFF, 0xFF, 0xFF]
            },
        }
    }

    pub fn inspector_on(options: Options, dark_stage: bool) -> Self {
        let default_ink = if dark_stage {
            [0xF4, 0xF4, 0xF5]
        } else {
            [0x18, 0x18, 0x1B]
        };
        let (kubai_accent, ink) = match options.color {
            Some(c) => (Some(c.rgb), Some(c.rgb)),
            None => (None, Some(default_ink)),
        };
        Self {
            kubai_accent,
            ink,
            stroke_width: options.stroke_width,
            variant: options.variant,
            line_variant: options.line_variant,
            line_shape: options.line_shape,
            background: if dark_stage {
                [0x18, 0x18, 0x1B]
            } else {
                [0xF4, 0xF4, 0xF5]
            },
        }
    }

    pub fn probe() -> Self {
        Self {
            kubai_accent: None,
            ink: None,
            stroke_width: 2.0,
            variant: KubaiVariant::Color,
            line_variant: KubaiLineVariant::Outline,
            line_shape: KubaiLineShape::ROUND,
            background: [0xFF, 0xFF, 0xFF],
        }
    }

    fn kubai_style(self) -> KubaiStyle {
        match self.kubai_accent {
            Some([r, g, b]) => KubaiStyle {
                accent: KubaiRgb::new(r, g, b),
                variant: self.variant.real(),
                ..KubaiStyle::default()
            },
            None => KubaiStyle {
                variant: self.variant.real(),
                ..KubaiStyle::default()
            },
        }
    }

    fn kubai_duotone_style(self) -> KubaiDuotoneStyle {
        match self.kubai_accent {
            Some([r, g, b]) => KubaiDuotoneStyle {
                accent: KubaiRgb::new(r, g, b),
                ..KubaiDuotoneStyle::default()
            },
            None => KubaiDuotoneStyle::default(),
        }
    }

    fn kubai_line_style(self) -> KubaiLineStyle {
        let [br, bg, bb] = self.background;
        let base = KubaiLineStyle {
            background: KubaiRgb::new(br, bg, bb),
            stroke_width: self.stroke_width,
            variant: self.line_variant.real(),
            shape: self.line_shape,
            ..KubaiLineStyle::default()
        };
        match self.ink {
            Some([r, g, b]) => KubaiLineStyle {
                color: KubaiRgb::new(r, g, b),
                ..base
            },
            None => base,
        }
    }
}

/// Converts a kebab-case icon name to the PascalCase Rust/TSX identifier used by
/// `nsh-icons-lucide` and `nsh-icons-kubai`.
pub fn pascal_ident(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut cap = true;
    for ch in name.chars() {
        if ch == '-' || ch == '_' || ch == ' ' {
            cap = true;
        } else if cap {
            if out.is_empty() && ch.is_ascii_digit() {
                out.push('N');
            }
            out.extend(ch.to_uppercase());
            cap = false;
        } else {
            out.push(ch);
        }
    }
    out
}

/// A preset color swatch in the inspector palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accent {
    #[cfg_attr(not(test), allow(dead_code))]
    pub name: &'static str,
    pub name_key: &'static str,
    pub hex: &'static str,
    pub rgb: [u8; 3],
}

pub const ACCENTS: [Accent; 8] = [
    Accent {
        name: "Blue",
        name_key: "inspector.color.blue",
        hex: "#2563eb",
        rgb: [0x25, 0x63, 0xeb],
    },
    Accent {
        name: "Ink",
        name_key: "inspector.color.ink",
        hex: "#18181b",
        rgb: [0x18, 0x18, 0x1b],
    },
    Accent {
        name: "Indigo",
        name_key: "inspector.color.indigo",
        hex: "#4f46e5",
        rgb: [0x4f, 0x46, 0xe5],
    },
    Accent {
        name: "Violet",
        name_key: "inspector.color.violet",
        hex: "#7c3aed",
        rgb: [0x7c, 0x3a, 0xed],
    },
    Accent {
        name: "Emerald",
        name_key: "inspector.color.emerald",
        hex: "#059669",
        rgb: [0x05, 0x96, 0x69],
    },
    Accent {
        name: "Amber",
        name_key: "inspector.color.amber",
        hex: "#d97706",
        rgb: [0xd9, 0x77, 0x06],
    },
    Accent {
        name: "Rose",
        name_key: "inspector.color.rose",
        hex: "#e11d48",
        rgb: [0xe1, 0x1d, 0x48],
    },
    Accent {
        name: "Slate",
        name_key: "inspector.color.slate",
        hex: "#64748b",
        rgb: [0x64, 0x74, 0x8b],
    },
];

/// Arbitrary RGB ink color selected in the inspector (either a preset or custom color).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkColor {
    pub rgb: [u8; 3],
}

impl Default for InkColor {
    fn default() -> Self {
        Self::from_rgb(ACCENTS[0].rgb)
    }
}

impl InkColor {
    pub const fn from_rgb(rgb: [u8; 3]) -> Self {
        Self { rgb }
    }

    pub const fn packed(self) -> u32 {
        ((self.rgb[0] as u32) << 16) | ((self.rgb[1] as u32) << 8) | (self.rgb[2] as u32)
    }

    pub fn hex(self) -> String {
        let [r, g, b] = self.rgb;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    pub fn preset(self) -> Option<Accent> {
        ACCENTS
            .iter()
            .copied()
            .find(|accent| accent.rgb == self.rgb)
    }

    pub fn localized_name(self) -> String {
        match self.preset() {
            Some(accent) => crate::i18n::tr(accent.name_key),
            None => crate::i18n::tr("inspector.color_custom"),
        }
    }

    #[cfg(test)]
    pub fn name(self) -> &'static str {
        self.preset().map_or("Custom", |accent| accent.name)
    }

    /// Parses `#rgb`, `rgb`, `#rrggbb`, or `rrggbb` (case-insensitive, surrounding whitespace ignored).
    pub fn parse_hex(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if !hex.is_ascii() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        match hex.len() {
            3 => {
                let bytes = hex.as_bytes();
                let expand = |b: u8| -> Option<u8> {
                    let digit = (b as char).to_digit(16)? as u8;
                    Some(digit * 17)
                };
                Some(Self::from_rgb([
                    expand(bytes[0])?,
                    expand(bytes[1])?,
                    expand(bytes[2])?,
                ]))
            }
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::from_rgb([r, g, b]))
            }
            _ => None,
        }
    }

    pub fn to_hsla(self) -> nsh_core::Hsla {
        nsh_core::Hsla::from(nsh_core::prelude::rgb(self.packed()))
    }

    pub fn from_hsla(hsla: nsh_core::Hsla) -> Self {
        let rgba = hsla.to_rgb();
        let to_u8 = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self::from_rgb([to_u8(rgba.r), to_u8(rgba.g), to_u8(rgba.b)])
    }

    /// WCAG 2.x relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f32 {
        let linear = |byte: u8| {
            let s = f32::from(byte) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(self.rgb[0]) + 0.7152 * linear(self.rgb[1]) + 0.0722 * linear(self.rgb[2])
    }
}

/// Chooses whether the specimen light-table stage should use a dark backing so
/// the rendered artwork always maintains strong contrast against its mat.
pub fn preview_stage_is_dark(color: Option<InkColor>, ui_dark: bool, supports_color: bool) -> bool {
    if !supports_color {
        return false;
    }
    let Some(color) = color else {
        return ui_dark;
    };
    let lum = color.relative_luminance();
    if ui_dark { lum >= 0.08 } else { lum > 0.78 }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KubaiVariant {
    #[default]
    Color,
    Soft,
}

impl KubaiVariant {
    pub fn localized_label(self) -> String {
        crate::i18n::tr(match self {
            KubaiVariant::Color => "inspector.variant.color",
            KubaiVariant::Soft => "inspector.variant.soft",
        })
    }

    pub const fn real(self) -> KubaiVariantReal {
        match self {
            KubaiVariant::Color => KubaiVariantReal::Color,
            KubaiVariant::Soft => KubaiVariantReal::Soft,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KubaiLineVariant {
    #[default]
    Outline,
    LineDuo,
    Fill,
    SolidTint,
}

impl KubaiLineVariant {
    pub const ALL: [KubaiLineVariant; 4] = [
        KubaiLineVariant::Outline,
        KubaiLineVariant::LineDuo,
        KubaiLineVariant::Fill,
        KubaiLineVariant::SolidTint,
    ];

    pub fn localized_label(self) -> String {
        crate::i18n::tr(match self {
            KubaiLineVariant::Outline => "inspector.line_variant.outline",
            KubaiLineVariant::LineDuo => "inspector.line_variant.duo",
            KubaiLineVariant::Fill => "inspector.line_variant.fill",
            KubaiLineVariant::SolidTint => "inspector.line_variant.tint",
        })
    }

    pub const fn real(self) -> KubaiLineVariantReal {
        match self {
            KubaiLineVariant::Outline => KubaiLineVariantReal::Outline,
            KubaiLineVariant::LineDuo => KubaiLineVariantReal::LineDuo,
            KubaiLineVariant::Fill => KubaiLineVariantReal::Fill,
            KubaiLineVariant::SolidTint => KubaiLineVariantReal::SolidTint,
        }
    }
}

pub fn localized_line_preset(preset: KubaiLinePreset) -> String {
    crate::i18n::tr(match preset {
        KubaiLinePreset::Round => "inspector.shape_preset.round",
        KubaiLinePreset::Neutral => "inspector.shape_preset.neutral",
        KubaiLinePreset::Crisp => "inspector.shape_preset.crisp",
        KubaiLinePreset::Sharp => "inspector.shape_preset.sharp",
    })
}

pub fn format_line_shape_readout(shape: KubaiLineShape) -> String {
    if let Some(preset) = shape.preset() {
        format!(
            "{}  {:.0}",
            localized_line_preset(preset),
            preset.slider_stop()
        )
    } else if let Some(pt) = shape.slider_point() {
        format!("{pt:.0}")
    } else {
        let cap_label = crate::i18n::tr(match shape.cap {
            KubaiLineCap::Round => "inspector.shape_cap.round",
            KubaiLineCap::Flat => "inspector.shape_cap.flat",
        });
        format!(
            "{:.0} · {:.0} · {:.0} · {cap_label}",
            (shape.corner * 100.0).round(),
            (shape.smooth * 100.0).round(),
            (shape.space * 100.0).round(),
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnippetKind {
    #[default]
    Tsx,
    Rust,
}

impl SnippetKind {
    pub const ALL: [SnippetKind; 2] = [SnippetKind::Tsx, SnippetKind::Rust];

    pub const fn label(self) -> &'static str {
        match self {
            SnippetKind::Tsx => "TSX",
            SnippetKind::Rust => "Rust",
        }
    }

    pub fn localized_copy_label(self) -> String {
        crate::i18n::tr(match self {
            SnippetKind::Tsx => "inspector.copy_tsx",
            SnippetKind::Rust => "inspector.copy_rust",
        })
    }
}

pub const SIZE_MIN: f32 = 12.0;
pub const SIZE_MAX: f32 = 128.0;
pub const SIZE_PRESETS: [f32; 5] = [16.0, 24.0, 32.0, 48.0, 64.0];

pub const STROKE_MIN: f32 = 0.5;
pub const STROKE_MAX: f32 = 3.5;
pub const STROKE_PRESETS: [f32; 5] = [1.0, 1.5, 2.0, 2.5, 3.0];

pub fn normalize_size(size: f32) -> f32 {
    if !size.is_finite() {
        return 32.0;
    }
    ((size.clamp(SIZE_MIN, SIZE_MAX) * 100.0).round()) / 100.0
}

pub fn normalize_stroke_width(width: f32) -> f32 {
    if !width.is_finite() {
        return 2.0;
    }
    ((width.clamp(STROKE_MIN, STROKE_MAX) * 100.0).round()) / 100.0
}

/// Formats a normalized value as a valid Rust `f32` literal (`1.0`, `24.5`, `1.73`).
pub fn format_rust_f32(value: f32) -> String {
    let hundredths = (value * 100.0).round() as i32;
    if hundredths % 10 != 0 {
        format!("{:.2}", hundredths as f32 / 100.0)
    } else {
        format!("{:.1}", hundredths as f32 / 100.0)
    }
}

/// Formats a normalized `[0.0, 1.0]` shape axis as a Rust `f32` literal preserving milli-precision (`1.0`, `0.35`, `0.939`).
pub fn format_rust_f32_3(value: f32) -> String {
    let millis = (value * 1000.0).round() as i32;
    if millis % 10 != 0 {
        format!("{:.3}", millis as f64 / 1000.0)
    } else if millis % 100 != 0 {
        format!("{:.2}", millis as f64 / 1000.0)
    } else {
        format!("{:.1}", millis as f64 / 1000.0)
    }
}

/// Formats a normalized value compactly for TSX/SVG attributes and size readouts (`32`, `24.5`, `1.73`).
pub fn format_decimal_attr(value: f32) -> String {
    let hundredths = (value * 100.0).round() as i32;
    if hundredths % 100 == 0 {
        format!("{}", hundredths / 100)
    } else if hundredths % 10 == 0 {
        format!("{:.1}", hundredths as f32 / 100.0)
    } else {
        format!("{:.2}", hundredths as f32 / 100.0)
    }
}

pub fn format_size_display(size: f32) -> String {
    format_decimal_attr(normalize_size(size))
}

/// Formats stroke width for UI readouts and Rust `f32` literals (`1.0`, `1.5`, `1.73`).
pub fn format_stroke_display(width: f32) -> String {
    format_rust_f32(normalize_stroke_width(width))
}

/// Formats stroke width compactly for SVG/TSX attributes (`1`, `1.5`, `1.73`).
pub fn format_stroke_attr(width: f32) -> String {
    format_decimal_attr(normalize_stroke_width(width))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    pub size: f32,
    /// `None` uses the icon library's native default color ("Original").
    pub color: Option<InkColor>,
    pub stroke_width: f32,
    pub variant: KubaiVariant,
    pub line_variant: KubaiLineVariant,
    pub line_shape: KubaiLineShape,
    pub motion: bool,
    pub playback: PlaybackOptions,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: 32.0,
            color: None,
            stroke_width: 2.0,
            variant: KubaiVariant::Color,
            line_variant: KubaiLineVariant::Outline,
            line_shape: KubaiLineShape::ROUND,
            motion: true,
            playback: PlaybackOptions::default(),
        }
    }
}

impl Options {
    pub fn color(self) -> Option<InkColor> {
        self.color
    }
}

/// Filters the currently loaded index of `library` by `query`, `category`, and `motion_filter`.
pub fn filter(
    library: Library,
    query: &str,
    category: Option<&str>,
    motion_filter: MotionFilter,
) -> Vec<Item> {
    let Some(idx) = library.index() else {
        return Vec::new();
    };
    let raw_trimmed = query.trim();
    let needle = search::normalize(raw_trimmed);
    let trimmed = needle.trim();
    if !raw_trimmed.is_empty() && trimmed.is_empty() {
        return Vec::new();
    }
    idx.display_order
        .iter()
        .copied()
        .filter(|&i| motion_filter.matches_flag(idx.records[i as usize].is_animated()))
        .filter(|&i| category.is_none_or(|c| idx.has_category(i, c)))
        .filter(|&i| trimmed.is_empty() || search::matches(&idx.haystacks[i as usize], trimmed))
        .map(|index| Item { library, index })
        .collect()
}

pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn category_label(id: &str) -> String {
    let mut out = String::with_capacity(id.len());
    let mut capitalize = true;
    for ch in id.chars() {
        if ch == '-' || ch == '_' {
            out.push(' ');
            capitalize = true;
        } else if capitalize {
            out.extend(ch.to_uppercase());
            capitalize = false;
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn license(library: Library) -> &'static str {
    library.entry().license_url.as_str()
}

pub fn license_expression(item: Item) -> &'static str {
    let lib = item.library;
    if lib.kind() == CollectionKind::Publisher {
        if let Some(idx) = lib.index() {
            if let Some(per_icon) = crate::icon_licenses::license(lib.key(), idx.name(item.index)) {
                return per_icon;
            }
        }
    }
    lib.license_summary()
}

pub fn author(library: Library) -> &'static str {
    library.entry().author.as_str()
}

pub fn is_single_author(author: &str) -> bool {
    let trimmed = author.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    const MULTI_MARKERS: &[&str] = &[
        "contributors",
        "authors",
        "community",
        "various",
        " and ",
        " & ",
        " / ",
        "team",
        ";",
    ];
    if MULTI_MARKERS.iter().any(|m| lower.contains(m)) {
        return false;
    }
    if trimmed.contains(',') {
        const CORP_SUFFIXES: &[&str] = &["inc", "llc", "ltd", "gmbh", "corp", "co."];
        if !CORP_SUFFIXES.iter().any(|s| lower.contains(s)) {
            return false;
        }
    }
    true
}

pub fn author_homepage(author: &str, source: &str) -> Option<String> {
    if !is_single_author(author) {
        return None;
    }
    let trimmed = source.trim().trim_end_matches('/');
    let (scheme, rest) = trimmed
        .strip_prefix("https://")
        .map(|r| ("https://", r))
        .or_else(|| trimmed.strip_prefix("http://").map(|r| ("http://", r)))?;
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..host_end];
    let lower_host = host.to_ascii_lowercase();
    let bare_host = lower_host.strip_prefix("www.").unwrap_or(&lower_host);
    let path = rest.get(host_end + 1..).unwrap_or("");

    if bare_host == "github.com" || bare_host == "gitlab.com" {
        let owner = path.split('/').next().unwrap_or("").trim();
        if owner.is_empty() {
            return None;
        }
        return Some(format!("https://{bare_host}/{owner}"));
    }
    if bare_host == "npmjs.com" || bare_host == "figma.com" || host.is_empty() {
        return None;
    }
    Some(format!("{scheme}{host}"))
}

pub fn author_url(library: Library) -> Option<String> {
    author_homepage(author(library), library.upstream_source())
}

pub fn license_has_token(license: &str, token: &str) -> bool {
    license
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case(token))
}

pub fn can_color(item: Item, store: StoreSignals) -> bool {
    if license_has_token(license_expression(item), "ND") {
        return false;
    }
    match item.library.kind() {
        CollectionKind::KubaiLayered | CollectionKind::KubaiDuotone | CollectionKind::KubaiLine => {
            true
        }
        CollectionKind::Publisher => item
            .render_static(store, PreviewStyle::probe())
            .map_or(!item.library.entry().palette, |(_, supports)| supports),
    }
}

/// Returns `true` when a publisher icon's static pose uses `<mask>`, `<filter>`,
/// `<pattern>`, `<image>`, or `<text>` and therefore needs `render_icon` on native NSH.
pub fn needs_raster(item: Item, store: StoreSignals) -> bool {
    if item.library.kind() != CollectionKind::Publisher {
        return false;
    }
    item.render_static(store, PreviewStyle::probe())
        .is_some_and(|(markup, _)| nsh_icons_core::needs_raster_supersample(&markup))
}

pub fn gpl_family(license: &str) -> bool {
    ["GPL", "AGPL", "LGPL"]
        .into_iter()
        .any(|token| license_has_token(license, token))
}

pub fn source_required(library: Library) -> bool {
    if library.kind() != CollectionKind::Publisher {
        return false;
    }
    crate::icon_licenses::BUNDLED_SOURCE
        .binary_search(&library.key())
        .is_ok()
}

pub fn source_url(library: Library) -> Option<String> {
    if !source_required(library) {
        return None;
    }
    Some(format!(
        "{REPOSITORY}/tree/{REPOSITORY_COMMIT}/crates/nsh-icons-{}/source",
        library.key()
    ))
}

/// Formats the install command snippet placed directly above the usage code block.
pub fn install_snippet(item: Item) -> String {
    let crate_name = item.library.crate_name();
    let version = env!("CARGO_PKG_VERSION");
    format!(
        "nsh add nsh-icons-core\n\
         nsh add {crate_name}\n\
         # Cargo.toml: {crate_name} = \"{version}\""
    )
}

fn tsx_playback_attrs(playback: PlaybackOptions) -> String {
    let mut out = String::new();
    if playback.repeat != RepeatMode::Auto {
        out.push_str(&format!(" repeat=\"{}\"", playback.repeat.as_str()));
    }
    if (playback.speed - 1.0).abs() >= 0.01 {
        out.push_str(
            &format!(" speed={{{:.2}}}", playback.speed)
                .replace(".00}", "}")
                .replace("0}", "}"),
        );
    }
    if playback.start_frame > 0.001 {
        out.push_str(&format!(" startFrame={{{:.2}}}", playback.start_frame));
    }
    if playback.end_frame < 0.999 {
        out.push_str(&format!(" endFrame={{{:.2}}}", playback.end_frame));
    }
    out
}

/// Formats an `nshm` TSX or Rust usage snippet matching `item` and `options`.
pub fn snippet(
    item: Item,
    options: Options,
    supports_color: bool,
    needs_raster: bool,
    kind: SnippetKind,
) -> String {
    let explicit_color = if supports_color {
        options.color()
    } else {
        None
    };
    let size = normalize_size(options.size);
    let size_tsx = format_decimal_attr(size);
    let size_rust = format_rust_f32(size);
    let name = item.name();
    let lib = item.library;

    if kind == SnippetKind::Tsx {
        return match lib.kind() {
            CollectionKind::KubaiLayered => {
                let ident = pascal_ident(&name);
                let variant = match options.variant {
                    KubaiVariant::Color => "color",
                    KubaiVariant::Soft => "soft",
                };
                let accent_line = explicit_color
                    .map(|c| format!("\n  accent=\"{}\"", c.hex()))
                    .unwrap_or_default();
                let animated = if options.motion { "\n  animated" } else { "" };
                format!(
                    "import {{ KubaiIcon, {ident} }} from \"nsh-icons-kubai\";\n\
                     \n\
                     <KubaiIcon\n\
                     \x20 icon={{{ident}}}\n\
                     \x20 size={{{size_tsx}}}\n\
                     \x20 variant=\"{variant}\"{accent_line}{animated}\n\
                     />\n"
                )
            }
            CollectionKind::KubaiDuotone => {
                let ident = pascal_ident(&name);
                let accent_line = explicit_color
                    .map(|c| format!("\n  accent=\"{}\"", c.hex()))
                    .unwrap_or_default();
                let animated = if options.motion { "\n  animated" } else { "" };
                format!(
                    "import {{ KubaiDuotoneIcon, {ident} }} from \"nsh-icons-kubai/duotone\";\n\
                     \n\
                     <KubaiDuotoneIcon\n\
                     \x20 icon={{{ident}}}\n\
                     \x20 size={{{size_tsx}}}{accent_line}{animated}\n\
                     />\n"
                )
            }
            CollectionKind::KubaiLine => {
                let ident = pascal_ident(&name);
                let variant = options.line_variant.real().as_str();
                let stroke = if (options.stroke_width - 2.0).abs() > 0.005 {
                    format!(
                        "\n  strokeWidth={{{}}}",
                        format_stroke_attr(options.stroke_width)
                    )
                } else {
                    String::new()
                };
                let shape_lines = if options.line_shape.is_round() {
                    String::new()
                } else if let Some(preset) = options.line_shape.preset() {
                    format!("\n  shape=\"{}\"", preset.as_str())
                } else if let Some(pt) = options.line_shape.slider_point() {
                    format!("\n  shape=\"{}\"", format_decimal_attr(pt as f32))
                } else {
                    let shape = options.line_shape.normalized();
                    format!(
                        "\n  corners={{{}}}\n  curves={{{}}}\n  spacing={{{}}}\n  lineEnds=\"{}\"",
                        format_decimal_attr(shape.corner * 100.0),
                        format_decimal_attr(shape.smooth * 100.0),
                        format_decimal_attr(shape.space * 100.0),
                        shape.cap.as_str(),
                    )
                };
                let color_line = explicit_color
                    .map(|c| format!("\n  color=\"{}\"", c.hex()))
                    .unwrap_or_default();
                let animated = if options.motion { "\n  animated" } else { "" };
                format!(
                    "import {{ KubaiLineIcon, {ident} }} from \"nsh-icons-kubai/line\";\n\
                     \n\
                     <KubaiLineIcon\n\
                     \x20 icon={{{ident}}}\n\
                     \x20 size={{{size_tsx}}}\n\
                     \x20 variant=\"{variant}\"{stroke}{shape_lines}{color_line}{animated}\n\
                     />\n"
                )
            }
            CollectionKind::Publisher => {
                let stroke_attr =
                    if lib.supports_stroke_width() && (options.stroke_width - 2.0).abs() > 0.005 {
                        format!(
                            " strokeWidth={{{}}}",
                            format_stroke_attr(options.stroke_width)
                        )
                    } else {
                        String::new()
                    };
                let color_attr = explicit_color
                    .map(|c| format!(" color=\"{}\"", c.hex()))
                    .unwrap_or_default();
                let animated_attr = if options.motion && item.supports_motion() {
                    format!(" animated{}", tsx_playback_attrs(options.playback))
                } else {
                    String::new()
                };
                format!(
                    "import {{ Icon }} from \"nsh-icons-core\";\n\
                     import {{ icon }} from \"nsh-icons-{prefix}\";\n\
                     \n\
                     <Icon icon={{icon({name:?})}} size={{{size_tsx}}}{stroke_attr}{color_attr}{animated_attr} />\n",
                    prefix = lib.key(),
                )
            }
        };
    }

    // Rust usage
    match lib.kind() {
        CollectionKind::Publisher => {
            let import = format!("nsh_icons_{}", lib.key().replace('-', "_"));
            if options.motion && item.supports_motion() {
                let color_arg = match explicit_color {
                    Some(c) => {
                        let [r, g, b] = c.rgb;
                        format!("Some(Rgb::new({r}, {g}, {b}))")
                    }
                    None => "None".to_owned(),
                };
                let rgb_import = if explicit_color.is_some() {
                    ", Rgb"
                } else {
                    ""
                };
                if !options.playback.is_default() {
                    let p = options.playback;
                    let repeat_variant = match p.repeat {
                        RepeatMode::Auto => "RepeatMode::Auto",
                        RepeatMode::Once => "RepeatMode::Once",
                        RepeatMode::Loop => "RepeatMode::Loop",
                    };
                    return format!(
                        "// {name} · {license}\n\
                         use nsh_core::prelude::*;\n\
                         use nsh_icons_core::{{hover_icon_with, PlaybackOptions, RepeatMode{rgb_import}}};\n\
                         use {import}::COLLECTION;\n\n\
                         let glyph = COLLECTION.icon({name:?}).unwrap();\n\
                         let playback = PlaybackOptions {{\n\
                         \x20   repeat: {repeat_variant},\n\
                         \x20   speed: {:.2},\n\
                         \x20   start_frame: {:.2},\n\
                         \x20   end_frame: {:.2},\n\
                         }};\n\
                         let icon = hover_icon_with(glyph, {color_arg}, playback).size(px({size_rust}));\n",
                        p.speed,
                        p.start_frame,
                        p.end_frame,
                        license = license_expression(item),
                    );
                }
                return format!(
                    "// {name} · {license}\n\
                     use nsh_core::prelude::*;\n\
                     use nsh_icons_core::{{hover_icon{rgb_import}}};\n\
                     use {import}::COLLECTION;\n\n\
                     let glyph = COLLECTION.icon({name:?}).unwrap();\n\
                     let icon = hover_icon(glyph, {color_arg}).size(px({size_rust}));\n",
                    license = license_expression(item),
                );
            }
            if lib.supports_stroke_width() && (options.stroke_width - 2.0).abs() > 0.005 {
                let color_arg = match explicit_color {
                    Some(c) => {
                        let [r, g, b] = c.rgb;
                        format!("Some(Rgb::new({r}, {g}, {b}))")
                    }
                    None => "None".to_owned(),
                };
                let rgb_import = if explicit_color.is_some() {
                    ", Rgb"
                } else {
                    ""
                };
                let stroke_rust = format_stroke_display(options.stroke_width);
                let use_core = if explicit_color.is_some() {
                    "use nsh_icons_core::{Rgb, render_icon_with_stroke};"
                } else {
                    "use nsh_icons_core::render_icon_with_stroke;"
                };
                if needs_raster {
                    return format!(
                        "// {name} · {license}\n\
                         {use_core}\n\
                         use {import}::COLLECTION;\n\n\
                         let glyph = COLLECTION.icon({name:?}).unwrap();\n\
                         let icon = render_icon_with_stroke(glyph, {color_arg}, {stroke_rust}, {size_rust});\n",
                        license = license_expression(item),
                    );
                }
                return format!(
                    "// {name} · {license}\n\
                     use nsh_core::prelude::*;\n\
                     use nsh_icons_core::{{icon_with_stroke{rgb_import}}};\n\
                     use {import}::COLLECTION;\n\n\
                     let glyph = COLLECTION.icon({name:?}).unwrap();\n\
                     let icon = icon_with_stroke(glyph, {color_arg}, {stroke_rust}).size(px({size_rust}));\n",
                    license = license_expression(item),
                );
            }
            if needs_raster {
                let color_arg = match explicit_color {
                    Some(c) => {
                        let [r, g, b] = c.rgb;
                        format!("Some(Rgb::new({r}, {g}, {b}))")
                    }
                    None => "None".to_owned(),
                };
                let use_core = if explicit_color.is_some() {
                    "use nsh_icons_core::{Rgb, render_icon};"
                } else {
                    "use nsh_icons_core::render_icon;"
                };
                return format!(
                    "// {name} · {license}\n\
                     {use_core}\n\
                     use {import}::COLLECTION;\n\n\
                     let glyph = COLLECTION.icon({name:?}).unwrap();\n\
                     let icon = render_icon(glyph, {color_arg}, {size_rust});\n",
                    license = license_expression(item),
                );
            }
            let (factory, color_import, color_arg) = match explicit_color {
                Some(c) => {
                    let [r, g, b] = c.rgb;
                    ("icon_with", ", Rgb", format!(", Rgb::new({r}, {g}, {b})"))
                }
                None => ("icon", "", String::new()),
            };
            format!(
                "// {name} · {license}\n\
                 use nsh_core::prelude::*;\n\
                 use {import}::{{COLLECTION, {factory}{color_import}}};\n\n\
                 let glyph = COLLECTION.icon({name:?}).unwrap();\n\
                 let icon = {factory}(glyph{color_arg}).size(px({size_rust}));\n",
                license = license_expression(item),
            )
        }
        CollectionKind::KubaiLayered => {
            let glyph = pascal_ident(&name);
            let variant = options.variant;
            let fn_name = if options.motion {
                "hover_icon"
            } else {
                "icon_with"
            };
            let rgb_import = if explicit_color.is_some() {
                ", Rgb"
            } else {
                ""
            };
            let accent_line = explicit_color
                .map(|c| {
                    let [r, g, b] = c.rgb;
                    format!("\n    accent: Rgb::new({r}, {g}, {b}),")
                })
                .unwrap_or_default();
            format!(
                "use nsh_core::prelude::*;\n\
                 use nsh_icons_kubai::{{{fn_name}, Icon, IconStyle{rgb_import}, Variant}};\n\
                 \n\
                 let style = IconStyle {{{accent_line}\n\
                 \x20   variant: Variant::{variant:?},\n\
                 \x20   ..IconStyle::default()\n\
                 }};\n\
                 let icon = {fn_name}(Icon::{glyph}, style).size(px({size_rust}));\n"
            )
        }
        CollectionKind::KubaiDuotone => {
            let glyph = pascal_ident(&name);
            let fn_name = if options.motion {
                "hover_icon"
            } else {
                "icon_with"
            };
            match explicit_color {
                Some(c) => {
                    let [r, g, b] = c.rgb;
                    format!(
                        "use nsh_core::prelude::*;\n\
                         use nsh_icons_kubai::{{Rgb, duotone::{{self, Icon, IconStyle}}}};\n\
                         \n\
                         let style = IconStyle {{\n\
                         \x20   accent: Rgb::new({r}, {g}, {b}),\n\
                         \x20   ..IconStyle::default()\n\
                         }};\n\
                         let icon = duotone::{fn_name}(Icon::{glyph}, style).size(px({size_rust}));\n"
                    )
                }
                None => format!(
                    "use nsh_core::prelude::*;\n\
                     use nsh_icons_kubai::duotone::{{self, Icon, IconStyle}};\n\
                     \n\
                     let icon = duotone::{fn_name}(Icon::{glyph}, IconStyle::default()).size(px({size_rust}));\n"
                ),
            }
        }
        CollectionKind::KubaiLine => {
            let glyph = pascal_ident(&name);
            let line_variant = options.line_variant.real();
            let fn_name = if options.motion {
                "hover_icon"
            } else {
                "icon_with"
            };
            let (shape_imports, shape_line) = if options.line_shape.is_round() {
                ("", String::new())
            } else if let Some(preset) = options.line_shape.preset() {
                let const_name = match preset {
                    KubaiLinePreset::Round => "ROUND",
                    KubaiLinePreset::Neutral => "NEUTRAL",
                    KubaiLinePreset::Crisp => "CRISP",
                    KubaiLinePreset::Sharp => "SHARP",
                };
                (
                    ", LineShape",
                    format!("\n    shape: LineShape::{const_name},"),
                )
            } else if let Some(pt) = options.line_shape.slider_point() {
                (
                    ", LineShape",
                    format!(
                        "\n    shape: LineShape::from_slider({}),",
                        format_rust_f32(pt as f32)
                    ),
                )
            } else {
                let shape = options.line_shape.normalized();
                let cap_variant = match shape.cap {
                    KubaiLineCap::Round => "Round",
                    KubaiLineCap::Flat => "Flat",
                };
                (
                    ", LineCap, LineShape",
                    format!(
                        "\n    shape: LineShape::new({}, {}, {}, LineCap::{cap_variant}),",
                        format_rust_f32_3(shape.corner),
                        format_rust_f32_3(shape.smooth),
                        format_rust_f32_3(shape.space),
                    ),
                )
            };
            let (import_line, color_line) = match explicit_color {
                Some(c) => {
                    let [r, g, b] = c.rgb;
                    (
                        format!(
                            "use nsh_icons_kubai::{{Rgb, line::{{self, Icon, IconStyle{shape_imports}, Variant}}}};"
                        ),
                        format!("\n    color: Rgb::new({r}, {g}, {b}),"),
                    )
                }
                None => (
                    format!(
                        "use nsh_icons_kubai::line::{{self, Icon, IconStyle{shape_imports}, Variant}};"
                    ),
                    String::new(),
                ),
            };
            format!(
                "use nsh_core::prelude::*;\n\
                 {import_line}\n\
                 \n\
                 let style = IconStyle {{{color_line}\n\
                 \x20   stroke_width: {},\n\
                 \x20   variant: Variant::{line_variant:?},{shape_line}\n\
                 \x20   ..IconStyle::default()\n\
                 }};\n\
                 let icon = line::{fn_name}(Icon::{glyph}, style).size(px({size_rust}));\n",
                format_stroke_display(options.stroke_width)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{load_chunk_sync, load_index_sync, load_license_sync};

    #[test]
    fn manifest_includes_new_animated_collections() {
        let keys: Vec<&str> = Library::all().map(Library::key).collect();
        for expected in [
            "lucide",
            "kubai",
            "kubai-duotone",
            "kubai-line",
            "line-md",
            "svg-loaders",
            "heroicons-animated",
            "lucide-animated",
            "animateicons",
            "svg-spinners",
            "meteocons",
        ] {
            assert!(keys.contains(&expected), "missing {expected} in manifest");
        }
        assert!(animated_set_count() >= 10);
    }

    #[test]
    fn lazy_packs_decode_and_sample_animated_frames_across_sets() {
        for key in [
            "lucide",
            "kubai",
            "kubai-duotone",
            "kubai-line",
            "line-md",
            "svg-loaders",
            "heroicons-animated",
            "lucide-animated",
            "animateicons",
            "svg-spinners",
        ] {
            let lib = Library::all()
                .find(|l| l.key() == key)
                .unwrap_or_else(|| panic!("missing {key}"));
            let idx = load_index_sync(lib.0);
            assert!(!idx.records.is_empty(), "{key} index is empty");
            let first = idx.records[0];
            let chunk = load_chunk_sync(lib.0, false, first.chunk_id);
            let raw = &chunk[first.raw_off as usize..(first.raw_off + first.raw_len) as usize];
            assert!(!raw.is_empty());

            // Verify license pack loads cleanly too.
            let lic = load_license_sync(lib.license_key());
            assert!(!lic.text.is_empty(), "{key} license text empty");

            // For animated publisher sets, verify compiled NI01 frames produce valid resvg trees.
            if lib.kind() == CollectionKind::Publisher {
                if let Some((i, rec)) = idx
                    .records
                    .iter()
                    .enumerate()
                    .find(|(_, r)| r.is_animated())
                {
                    let c = load_chunk_sync(lib.0, false, rec.chunk_id);
                    let bytes = inflate_bytes(
                        &c[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize],
                    )
                    .expect("valid ni01 bytes");
                    let compiled = CompiledIcon::decode(&bytes).unwrap_or_else(|e| {
                        panic!("{key}/{} invalid NI01: {e}", idx.name(i as u32))
                    });
                    let anim = compiled.anim.unwrap_or_else(|| {
                        panic!("{key}/{} should have animation spec", idx.name(i as u32))
                    });
                    let t_mid = anim.sample_time_for_frame(2, 4);
                    let mid = nsh_icons_core::emit_compiled_svg(
                        &compiled,
                        RenderOptions {
                            time_secs: Some(t_mid),
                            color: Some(CoreRgb::new(0xb8, 0x4a, 0x27)),
                            apply_bleed: true,
                            ..RenderOptions::default()
                        },
                    );
                    let tree = resvg::usvg::Tree::from_str(
                        &mid,
                        &resvg::usvg::Options::default(),
                        &resvg::usvg::Resolvers::default(),
                    )
                    .unwrap_or_else(|e| {
                        panic!(
                            "{key}/{} frame failed resvg parse: {e}\n{mid}",
                            idx.name(i as u32)
                        )
                    });
                    assert!(tree.size().width() > 0.0 && tree.size().height() > 0.0);
                    assert!(anim.spec.duration_ms() >= 100.0);
                }
            }
        }
    }

    #[test]
    fn search_multilingual_works_on_lazy_loaded_lucide_index() {
        let lucide = Library::by_key("lucide").expect("lucide");
        let _ = load_index_sync(lucide.0);
        let hits = filter(lucide, "文件夹", None, MotionFilter::All);
        assert!(
            hits.iter().any(|item| item.name() == "folder"),
            "expected Chinese query 文件夹 to match folder"
        );
        assert!(
            filter(lucide, ".", None, MotionFilter::All).is_empty(),
            "punctuation-only query must return 0 matches instead of all icons"
        );
        assert!(
            filter(lucide, "   ", None, MotionFilter::All).len() > 1000,
            "whitespace-only query must preserve normal browse list"
        );
    }

    #[test]
    fn grid_preview_style_keeps_kubai_default_accent_identical_for_static_and_motion() {
        let grid_style = PreviewStyle::grid([0x1c, 0x19, 0x17], false);
        assert_eq!(grid_style.kubai_style(), KubaiStyle::default());
        assert_eq!(
            grid_style.kubai_duotone_style(),
            KubaiDuotoneStyle::default()
        );
        assert_eq!(
            grid_style.kubai_line_style().color,
            KubaiRgb::new(0x1c, 0x19, 0x17)
        );

        // Verify actual Kubai Layered arrow-right rest & frame[0] share the exact same default accent.
        let kubai = Library::all().find(|l| l.key() == "kubai").expect("kubai");
        let idx = load_index_sync(kubai.0);
        let pos = (0..idx.records.len())
            .find(|&i| idx.name(i as u32) == "arrow-right")
            .expect("kubai/arrow-right");
        let rec = idx.records[pos];
        let mref = idx.motion[pos];
        let chunk = load_chunk_sync(kubai.0, false, rec.chunk_id);
        let mchunk = load_chunk_sync(kubai.0, true, mref.chunk_id);
        let raw = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
        let motion = &mchunk[mref.off as usize..(mref.off + mref.len) as usize];
        let rest_svg = nsh_icons_kubai::render_layered_template(
            raw,
            grid_style.kubai_style(),
            idx.tone(pos as u32),
        );
        let frames = nsh_icons_kubai::render_layered_frames(
            motion,
            grid_style.kubai_style(),
            idx.tone(pos as u32),
        );
        assert!(!frames.is_empty());
        assert!(
            !frames[0].contains("#B84A27") && !frames[0].contains("#b84a27"),
            "grid hover frame must not leak inspector accent color"
        );
        assert!(
            rest_svg.contains("#5393FF") || rest_svg.contains("#93BBFF"),
            "grid static preview should use default Kubai blue palette"
        );
        assert!(
            frames[0].contains("#5393FF") || frames[0].contains("#93BBFF"),
            "grid hover frame[0] should match static Kubai blue palette"
        );
    }

    #[test]
    fn animated_regression_icons_produce_distinct_rasterized_frames() {
        use std::collections::HashSet;
        let raster_hash = |svg: &str| -> u64 {
            let tree = resvg::usvg::Tree::from_str(
                svg,
                &resvg::usvg::Options::default(),
                &resvg::usvg::Resolvers::default(),
            )
            .unwrap_or_else(|e| panic!("failed resvg parse: {e}\n{svg}"));
            let mut pixmap = resvg::tiny_skia::Pixmap::new(24, 24).expect("pixmap");
            let sx = 24.0 / tree.size().width().max(1.0);
            let sy = 24.0 / tree.size().height().max(1.0);
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(sx, sy),
                &mut pixmap.as_mut(),
            );
            let mut h: u64 = 14695981039346656037;
            for &b in pixmap.data() {
                h ^= u64::from(b);
                h = h.wrapping_mul(1099511628211);
            }
            h
        };

        let cases = [
            ("struq", "adjust-draw"),
            ("struq", "agents-draw"),
            ("eos-icons", "atom-electron"),
            ("svg-spinners", "180-ring"),
            ("svg-spinners", "3-dots-fade"),
            ("svg-spinners", "12-dots-scale-rotate-smil"),
            ("svg-spinners", "pulse-ring"),
            ("svg-spinners", "pulse-rings-2"),
            ("svg-spinners", "wifi"),
            ("lucide-animated", "chevrons-down-up"),
            ("lucide-animated", "downvote"),
            ("lucide-animated", "menu"),
            ("lucide-animated", "battery-full"),
            ("lucide-animated", "construction"),
            ("animateicons", "activity"),
            ("animateicons", "align-center"),
            ("animateicons", "audio-lines"),
            ("animateicons", "component"),
            ("animateicons", "italic"),
        ];
        for (set_key, icon_name) in cases {
            let lib = Library::all()
                .find(|l| l.key() == set_key)
                .unwrap_or_else(|| panic!("missing library {set_key}"));
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .unwrap_or_else(|| panic!("missing {set_key}/{icon_name}"));
            let rec = idx.records[pos];
            assert!(
                rec.is_animated(),
                "{set_key}/{icon_name} must be flagged animated"
            );
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let bytes =
                inflate_bytes(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .expect("valid ni01");
            let compiled = CompiledIcon::decode(&bytes).expect("decode ni01");
            let anim = compiled
                .anim
                .unwrap_or_else(|| panic!("{set_key}/{icon_name} must produce an AnimationSpec"));
            let frames: Vec<String> = (0..9)
                .map(|fi| {
                    let t = anim.sample_time_for_frame(fi, 9);
                    nsh_icons_core::emit_compiled_svg(
                        &compiled,
                        RenderOptions {
                            time_secs: Some(t),
                            color: Some(CoreRgb::new(0x1c, 0x19, 0x17)),
                            apply_bleed: true,
                            ..RenderOptions::default()
                        },
                    )
                })
                .collect();
            let uniq: HashSet<u64> = frames.iter().map(|f| raster_hash(f)).collect();
            assert!(
                uniq.len() >= 2,
                "{set_key}/{icon_name} rendered identical pixels across all sampled frames"
            );
        }

        // Targeted contract assertions for R3–R8 across real published NI01 packs:
        let load_compiled = |set_key: &str, icon_name: &str| -> CompiledIcon {
            let lib = Library::all().find(|l| l.key() == set_key).unwrap();
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .unwrap();
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let bytes =
                inflate_bytes(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .unwrap();
            CompiledIcon::decode(&bytes).unwrap()
        };

        // R3: All 12 cyclic fill="freeze" svg-spinners SMIL icons must loop continuously.
        for spinner in [
            "3-dots-fade-smil",
            "3-dots-move-smil",
            "6-dots-scale-smil",
            "bars-fade-smil",
            "bars-scale-fade-smil",
            "blocks-shuffle-2-smil",
            "blocks-shuffle-3-smil",
            "pulse-2-smil",
            "pulse-3-smil",
            "pulse-multiple-smil",
            "wifi-fade-smil",
            "wifi-smil",
        ] {
            let compiled = load_compiled("svg-spinners", spinner);
            let spec = compiled.animation_spec().unwrap();
            assert!(
                spec.loops(),
                "svg-spinners/{spinner} must be classified as Loop"
            );
        }

        // R4: Delayed `both` accent strokes in struq/adjust-draw must stay hidden at t=0.0.
        let struq = load_compiled("struq", "adjust-draw");
        let struq_t0 = nsh_icons_core::emit_compiled_svg(
            &struq,
            RenderOptions {
                time_secs: Some(0.0),
                ..RenderOptions::default()
            },
        );
        // At t=0.0, all 6 opacity=0 lines are omitted (or opacity="0") so none draw visible strokes.
        let struq_t0_px = raster_hash(&struq_t0);
        let struq_t1 = nsh_icons_core::emit_compiled_svg(
            &struq,
            RenderOptions {
                time_secs: Some(0.8),
                ..RenderOptions::default()
            },
        );
        assert_ne!(
            struq_t0_px,
            raster_hash(&struq_t1),
            "struq/adjust-draw must reveal strokes over time"
        );

        // R5: animateicons/activity static pose must stay solid while animated frames use dasharray.
        let act = load_compiled("animateicons", "activity");
        let act_static = nsh_icons_core::emit_compiled_svg(&act, RenderOptions::default());
        assert!(
            !act_static.contains("stroke-dasharray=\"60 120\""),
            "activity static pose must not be dashed: {act_static}"
        );
        let act_anim = act.anim.unwrap();
        let act_mid = nsh_icons_core::emit_compiled_svg(
            &act,
            RenderOptions {
                time_secs: Some(act_anim.sample_time_for_frame(2, 5)),
                ..RenderOptions::default()
            },
        );
        assert!(
            act_mid.contains("stroke-dasharray=\"60 120\""),
            "activity mid: {act_mid}"
        );

        // R6: lucide-animated/battery-full fades all 3 bars out together by t=0.4s.
        let bat = load_compiled("lucide-animated", "battery-full");
        let bat_t0 = nsh_icons_core::emit_compiled_svg(
            &bat,
            RenderOptions {
                time_secs: Some(0.0),
                ..RenderOptions::default()
            },
        );
        let bat_t04 = nsh_icons_core::emit_compiled_svg(
            &bat,
            RenderOptions {
                time_secs: Some(0.4),
                ..RenderOptions::default()
            },
        );
        assert_ne!(
            raster_hash(&bat_t0),
            raster_hash(&bat_t04),
            "battery-full must fade bars by t=0.4s"
        );

        // R7: lucide-animated/construction stripes must loop indefinitely.
        let con = load_compiled("lucide-animated", "construction");
        assert!(
            con.animation_spec().unwrap().loops(),
            "lucide-animated/construction must loop"
        );
    }

    #[test]
    fn ink_color_parses_hex_roundtrips_hsla_and_drives_snippets_and_stage_contrast() {
        assert_eq!(
            InkColor::parse_hex("#10B981"),
            Some(InkColor::from_rgb([0x10, 0xb9, 0x81]))
        );
        assert_eq!(
            InkColor::parse_hex("f97316"),
            Some(InkColor::from_rgb([0xf9, 0x73, 0x16]))
        );
        assert_eq!(
            InkColor::parse_hex("#0af"),
            Some(InkColor::from_rgb([0x00, 0xaa, 0xff]))
        );
        assert_eq!(InkColor::parse_hex("#12345"), None);
        assert_eq!(InkColor::parse_hex("not-a-color"), None);
        assert_eq!(InkColor::parse_hex("#中文"), None);
        assert_eq!(InkColor::parse_hex("你好"), None);
        assert_eq!(InkColor::parse_hex("€aab"), None);
        assert_eq!(InkColor::parse_hex("#+a00ff"), None);
        assert_eq!(InkColor::parse_hex("#00+bff"), None);
        assert_eq!(InkColor::parse_hex("#-a00ff"), None);

        let custom = InkColor::from_rgb([0xff, 0x55, 0x00]);
        assert_eq!(custom.name(), "Custom");
        assert_eq!(custom.hex(), "#ff5500");
        assert_eq!(InkColor::from_hsla(custom.to_hsla()), custom);

        // Adaptive stage contrast: dark UI keeps dark stage for vivid ink,
        // flips to light stage for near-black ink; light UI flips to dark stage for white ink.
        assert!(preview_stage_is_dark(
            Some(InkColor::from_rgb([0x25, 0x63, 0xeb])),
            true,
            true
        ));
        assert!(!preview_stage_is_dark(
            Some(InkColor::from_rgb([0x18, 0x18, 0x1b])),
            true,
            true
        ));
        assert!(!preview_stage_is_dark(
            Some(InkColor::from_rgb([0x25, 0x63, 0xeb])),
            false,
            true
        ));
        assert!(preview_stage_is_dark(
            Some(InkColor::from_rgb([0xff, 0xff, 0xff])),
            false,
            true
        ));
        assert!(!preview_stage_is_dark(Some(custom), true, false));

        let lucide = Library::by_key("lucide").expect("lucide");
        let _ = load_index_sync(lucide.0);
        let item = lucide.opening_icon().expect("lucide opening icon");
        let default_tsx = snippet(item, Options::default(), true, false, SnippetKind::Tsx);
        assert!(
            !default_tsx.contains("color="),
            "Original (default) TSX snippet must omit explicit color attr: {default_tsx}"
        );
        assert!(
            default_tsx.contains("import { icon } from \"nsh-icons-lucide\";"),
            "Lucide TSX snippet should use unified icon() helper: {default_tsx}"
        );
        let default_rust = snippet(item, Options::default(), true, false, SnippetKind::Rust);
        assert!(
            default_rust.contains("COLLECTION.icon(") && !default_rust.contains("Rgb::new"),
            "Original (default) Rust snippet must use unified COLLECTION.icon without Rgb override: {default_rust}"
        );

        let light_orig = PreviewStyle::inspector_on(Options::default(), false);
        assert_eq!(light_orig.kubai_accent, None);
        assert_eq!(light_orig.ink, Some([0x18, 0x18, 0x1B]));
        let dark_orig = PreviewStyle::inspector_on(Options::default(), true);
        assert_eq!(dark_orig.kubai_accent, None);
        assert_eq!(dark_orig.ink, Some([0xF4, 0xF4, 0xF5]));

        let kubai = Library::all()
            .find(|l| l.key() == "kubai")
            .expect("kubai library");
        let _ = load_index_sync(kubai.0);
        let kubai_item = kubai.opening_icon().expect("kubai opening icon");
        let kubai_tsx = snippet(
            kubai_item,
            Options::default(),
            true,
            false,
            SnippetKind::Tsx,
        );
        assert!(
            !kubai_tsx.contains("accent="),
            "Original Kubai TSX snippet must omit accent override: {kubai_tsx}"
        );
        let kubai_rust = snippet(
            kubai_item,
            Options::default(),
            true,
            false,
            SnippetKind::Rust,
        );
        assert!(
            !kubai_rust.contains("Rgb::new"),
            "Original Kubai Rust snippet must omit Rgb override: {kubai_rust}"
        );

        let opts = Options {
            color: Some(custom),
            ..Options::default()
        };
        let tsx = snippet(item, opts, true, false, SnippetKind::Tsx);
        assert!(
            tsx.contains("color=\"#ff5500\""),
            "TSX snippet missing custom hex: {tsx}"
        );
        let rust = snippet(item, opts, true, false, SnippetKind::Rust);
        assert!(
            rust.contains("Rgb::new(255, 85, 0)"),
            "Rust snippet missing custom RGB: {rust}"
        );
    }

    #[test]
    fn global_search_pack_counts_matches_across_all_267_sets_including_cjk() {
        let index = crate::store::load_global_search_sync();
        let kubai = Library::all()
            .find(|l| l.key() == "kubai")
            .expect("kubai library");
        let arrow = crate::search::ExpandedQuery::parse("arrow");
        let arrow_counts = index.count_matches(&arrow, MotionFilter::All);
        assert_eq!(arrow_counts.len(), total_set_count());
        let matching_sets = arrow_counts.iter().filter(|&&c| c > 0).count();
        assert!(
            matching_sets >= 100,
            "expected >= 100 sets matching 'arrow', got {matching_sets}"
        );
        let lucide = Library::by_key("lucide").expect("lucide");
        assert!(arrow_counts[lucide.0 as usize] > 20);
        assert!(arrow_counts[kubai.0 as usize] > 10);

        let anim_arrow_counts = index.count_matches(&arrow, MotionFilter::Animated);
        assert_eq!(anim_arrow_counts[lucide.0 as usize], 0);
        assert!(anim_arrow_counts[kubai.0 as usize] > 10);

        let cjk_folder = crate::search::ExpandedQuery::parse("文件夹");
        let folder_counts = index.count_matches(&cjk_folder, MotionFilter::All);
        assert!(folder_counts[lucide.0 as usize] > 5);
        assert!(folder_counts[kubai.0 as usize] > 5);

        // Diacritic normalization & tag/category parity in global-search.pack:
        let openmoji = Library::all()
            .find(|l| l.key() == "openmoji")
            .expect("openmoji library");
        let pinata = crate::search::ExpandedQuery::parse("piñata");
        assert!(index.count_matches(&pinata, MotionFilter::All)[openmoji.0 as usize] >= 1);
        let squeezebox = crate::search::ExpandedQuery::parse("squeezebox");
        assert!(index.count_matches(&squeezebox, MotionFilter::All)[kubai.0 as usize] >= 1);
    }

    #[test]
    fn svg_spinners_real_pack_fixes_rotation_centers_px_interpolation_and_lcm_cycles() {
        let lib = Library::all()
            .find(|l| l.key() == "svg-spinners")
            .expect("svg-spinners");
        let idx = load_index_sync(lib.0);
        let load_compiled = |name: &str| -> CompiledIcon {
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == name)
                .unwrap_or_else(|| panic!("missing svg-spinners/{name}"));
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let bytes =
                inflate_bytes(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .expect("ni01 bytes");
            CompiledIcon::decode(&bytes).expect("decode ni01")
        };

        // 1. clock, dot-revolve & ring-resize emit clean SVG without CSS transform-origin leaks.
        for name in ["clock", "dot-revolve", "ring-resize"] {
            let compiled = load_compiled(name);
            let frame = nsh_icons_core::emit_compiled_svg(
                &compiled,
                RenderOptions {
                    time_secs: Some(0.375),
                    ..RenderOptions::default()
                },
            );
            assert!(
                !frame.contains("transform-origin"),
                "svg-spinners/{name} leaked CSS transform-origin: {frame}"
            );
            assert!(
                frame.contains("transform="),
                "svg-spinners/{name} should animate transform: {frame}"
            );
        }
        let rr = load_compiled("ring-resize");
        let rr_frame = nsh_icons_core::emit_compiled_svg(
            &rr,
            RenderOptions {
                time_secs: Some(0.5),
                ..RenderOptions::default()
            },
        );
        assert!(
            rr_frame.contains("stroke-linecap=\"round\"") && rr_frame.contains("stroke-dasharray="),
            "ring-resize must keep stroke-linecap and animate stroke-dasharray: {rr_frame}"
        );

        // 2. pulse interpolates `r: 0` -> `r: 11` smoothly without px unit leak.
        let pulse = load_compiled("pulse");
        let pulse_mid = nsh_icons_core::emit_compiled_svg(
            &pulse,
            RenderOptions {
                time_secs: Some(0.6),
                ..RenderOptions::default()
            },
        );
        assert!(
            !pulse_mid.contains("px"),
            "pulse leaked px unit: {pulse_mid}"
        );
        assert!(
            !pulse_mid.contains("r=\"0\"") && !pulse_mid.contains("r=\"11\""),
            "pulse must interpolate intermediate radius: {pulse_mid}"
        );

        // 3. 3-dots-bounce animates smoothly with no CSS timing attribute leak.
        let bounce_c = load_compiled("3-dots-bounce");
        let bounce = nsh_icons_core::emit_compiled_svg(
            &bounce_c,
            RenderOptions {
                time_secs: Some(0.15),
                ..RenderOptions::default()
            },
        );
        assert!(!bounce.contains("animation-timing-function"), "{bounce}");
        assert!(
            bounce.contains("transform="),
            "3-dots-bounce must animate transform: {bounce}"
        );

        // 4. ring-resize combines 2s + 1.5s into seamless 6000ms loop.
        assert!((rr.animation_spec().unwrap().duration_ms() - 6000.0).abs() < 1.0);

        // 5. Looping spinners produce representative non-degenerate still poses for grid thumbnails.
        let move_pose = nsh_icons_core::emit_compiled_svg(
            &load_compiled("3-dots-move"),
            RenderOptions::default(),
        );
        assert!(
            move_pose.matches("cx=\"").count() >= 3 && move_pose.matches("cx=\"4\"").count() < 4,
            "3-dots-move still pose should spread dots across viewBox: {move_pose}"
        );
        let rr_pose = nsh_icons_core::emit_compiled_svg(&rr, RenderOptions::default());
        assert!(
            rr_pose.contains("stroke-dasharray=") && !rr_pose.contains("transform-origin"),
            "ring-resize still pose must show arc gap without CSS transform-origin: {rr_pose}"
        );
        let wave_pose = nsh_icons_core::emit_compiled_svg(
            &load_compiled("blocks-wave"),
            RenderOptions::default(),
        );
        assert!(
            wave_pose.matches("width=\"7.33\"").count() < 9,
            "blocks-wave still pose should show shrinking wave blocks, not a solid square: {wave_pose}"
        );
    }

    #[test]
    fn static_poses_never_clip_resting_animations_and_ensure_viewbox() {
        let load_compiled = |key: &str, icon_name: &str| -> CompiledIcon {
            let lib = Library::all().find(|l| l.key() == key).expect(key);
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .expect(icon_name);
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let bytes =
                inflate_bytes(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .expect("ni01 bytes");
            CompiledIcon::decode(&bytes).expect("decode ni01")
        };

        // 1. lucide-animated/angry and animateicons/circle rest unclipped at base scale.
        for (key, icon_name) in [("lucide-animated", "angry"), ("animateicons", "circle")] {
            let compiled = load_compiled(key, icon_name);
            let st = nsh_icons_core::emit_compiled_svg(&compiled, RenderOptions::default());
            assert!(
                !st.contains("scale(1.2") && !st.contains("scale(1.08"),
                "{key}/{icon_name} static pose must not freeze oversized/squashed peak: {st}"
            );
        }

        // 2. Icons missing upstream viewBox (e.g. file-icons 512px, bx 24px) receive viewBox from dimensions.
        for (key, icon_name, expected_vb) in [
            ("file-icons", "1-c", "viewBox=\"0 0 512 512\""),
            ("bx", "8-ball", "viewBox=\"0 0 24 24\""),
        ] {
            let compiled = load_compiled(key, icon_name);
            let normalized = nsh_icons_core::emit_compiled_svg(&compiled, RenderOptions::default());
            assert!(
                normalized.contains(expected_vb),
                "{key}/{icon_name} missing normalized viewBox ({expected_vb}): {normalized}"
            );
        }

        // 3. svg-loaders/rings static pose keeps visible stroke-width (not 0).
        let rings = load_compiled("svg-loaders", "rings");
        let st = nsh_icons_core::emit_compiled_svg(&rings, RenderOptions::default());
        assert!(
            !st.contains("stroke-width=\"0\""),
            "svg-loaders/rings hid stroke: {st}"
        );
    }

    #[test]
    fn all_animated_icons_render_non_empty_static_preview() {
        let mut blank = Vec::new();
        let mut total_checked = 0usize;
        for lib in Library::all() {
            if lib.kind() != CollectionKind::Publisher || lib.animated_count() == 0 {
                continue;
            }
            let idx = load_index_sync(lib.0);
            let mut chunk_cache: std::collections::HashMap<u16, std::sync::Arc<[u8]>> =
                std::collections::HashMap::new();
            for i in 0..idx.records.len() {
                let rec = idx.records[i];
                if !rec.is_animated() {
                    continue;
                }
                total_checked += 1;
                let chunk = chunk_cache
                    .entry(rec.chunk_id)
                    .or_insert_with(|| load_chunk_sync(lib.0, false, rec.chunk_id));
                let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];
                let bytes = inflate_bytes(raw_slice).expect("ni01 bytes");
                let compiled = CompiledIcon::decode(&bytes).unwrap_or_else(|e| {
                    panic!("{}/{} invalid NI01: {e}", lib.key(), idx.name(i as u32))
                });
                let raster_px = |time_secs: Option<f32>| -> Option<usize> {
                    if let Some(pixels) = nsh_icons_core::rasterize_compiled_rgba(
                        &compiled,
                        24,
                        RenderOptions {
                            time_secs,
                            color: Some(CoreRgb::new(0x11, 0x11, 0x14)),
                            ..RenderOptions::default()
                        },
                    ) {
                        return Some(pixels.chunks_exact(4).filter(|p| p[3] >= 16).count());
                    }
                    let colored = nsh_icons_core::emit_compiled_svg(
                        &compiled,
                        RenderOptions {
                            time_secs,
                            color: Some(CoreRgb::new(0x11, 0x11, 0x14)),
                            ..RenderOptions::default()
                        },
                    );
                    let opt = resvg::usvg::Options::default();
                    let tree = resvg::usvg::Tree::from_str(
                        &colored,
                        &opt,
                        &resvg::usvg::Resolvers::default(),
                    )
                    .ok()?;
                    let mut pixmap = resvg::tiny_skia::Pixmap::new(24, 24).unwrap();
                    let sx = 24.0 / tree.size().width().max(1.0);
                    let sy = 24.0 / tree.size().height().max(1.0);
                    resvg::render(
                        &tree,
                        resvg::tiny_skia::Transform::from_scale(sx, sy),
                        &mut pixmap.as_mut(),
                    );
                    Some(pixmap.data().chunks_exact(4).filter(|p| p[3] >= 16).count())
                };
                let Some(visible_px) = raster_px(None) else {
                    blank.push((
                        lib.key().to_owned(),
                        idx.name(i as u32).to_owned(),
                        false,
                        0usize,
                        0usize,
                        "parse_err",
                    ));
                    continue;
                };
                if visible_px == 0 {
                    let known_upstream_empty = lib.key() == "heroicons-animated"
                        && matches!(
                            idx.name(i as u32),
                            "bars-2"
                                | "bars-3"
                                | "bars-4"
                                | "ellipsis-horizontal"
                                | "ellipsis-vertical"
                                | "list-bullet"
                                | "numbered-list"
                        );
                    if !known_upstream_empty {
                        blank.push((
                            lib.key().to_owned(),
                            idx.name(i as u32).to_owned(),
                            false,
                            0,
                            0,
                            "blank",
                        ));
                    }
                    continue;
                }
                if visible_px < 160
                    && let Some(anim) = compiled.anim
                {
                    let max_frame_px = (0..6)
                        .filter_map(|fi| raster_px(Some(anim.sample_time_for_frame(fi, 6))))
                        .max()
                        .unwrap_or(0);
                    let known_rest_hidden_accent = (lib.key() == "animateicons"
                        && matches!(idx.name(i as u32), "signal-zero" | "wifi-zero"))
                        || (lib.key() == "svg-spinners"
                            && idx.name(i as u32) == "3-dots-scale-smil"
                            && visible_px >= 20);
                    if !known_rest_hidden_accent
                        && max_frame_px > 0
                        && visible_px * 3 < max_frame_px
                    {
                        blank.push((
                            lib.key().to_owned(),
                            idx.name(i as u32).to_owned(),
                            false,
                            visible_px,
                            max_frame_px,
                            "sparse",
                        ));
                    }
                }
            }
        }
        eprintln!(
            "Checked {total_checked} animated publisher icons; blank count = {}",
            blank.len()
        );
        for item in blank.iter().take(60) {
            eprintln!("  BLANK: {:?}", item);
        }
        assert!(
            blank.is_empty(),
            "Found {} blank animated static previews (first 20: {:?})",
            blank.len(),
            &blank[..blank.len().min(20)]
        );
    }

    #[test]
    fn real_packs_verify_chess_bishop_airplane_and_line_md_mask_supersampling() {
        let load = |prefix: &str, icon_name: &str| -> CompiledIcon {
            let lib = Library::all()
                .find(|l| l.key() == prefix)
                .unwrap_or_else(|| panic!("{prefix} missing"));
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .unwrap_or_else(|| panic!("{prefix}/{icon_name} missing"));
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let bytes =
                inflate_bytes(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .expect("ni01 bytes");
            CompiledIcon::decode(&bytes).expect("decode ni01")
        };

        let bishop = load("lucide-animated", "chess-bishop");
        let bishop_bleed = bishop.anim.expect("chess-bishop anim").bleed_fraction;
        assert!(
            bishop_bleed > 0.25 && bishop_bleed <= 0.55,
            "chess-bishop must expand bleed above 0.25 to avoid clipping, got {bishop_bleed}"
        );

        let plane = load("lucide-animated", "airplane");
        let plane_t0 = nsh_icons_core::emit_compiled_svg(
            &plane,
            RenderOptions {
                time_secs: Some(0.0),
                ..RenderOptions::default()
            },
        );
        let plane_mid = nsh_icons_core::emit_compiled_svg(
            &plane,
            RenderOptions {
                time_secs: Some(0.55),
                ..RenderOptions::default()
            },
        );
        assert_ne!(
            plane_t0, plane_mid,
            "airplane must reveal speed lines during flight"
        );

        let cloud = load("line-md", "cloud-alt-off-filled");
        assert!(cloud.needs_raster());
    }

    #[test]
    fn lucide_animated_all_469_icons_animate_and_key_choreographies_match_upstream() {
        let lib = Library::all()
            .find(|l| l.key() == "lucide-animated")
            .expect("lucide-animated pack missing");
        let idx = load_index_sync(lib.0);
        assert!(
            idx.records.len() >= 469,
            "expected at least 469 lucide-animated icons"
        );

        let mut compiled_by_name = std::collections::HashMap::with_capacity(idx.records.len());
        for i in 0..idx.records.len() {
            let name = idx.name(i as u32).to_owned();
            let rec = idx.records[i];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let bytes =
                inflate_bytes(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .unwrap_or_else(|e| panic!("lucide-animated/{name} ni01 inflate: {e}"));
            let compiled = CompiledIcon::decode(&bytes)
                .unwrap_or_else(|e| panic!("lucide-animated/{name} ni01 decode: {e}"));
            let anim = compiled
                .anim
                .unwrap_or_else(|| panic!("lucide-animated/{name} has no animated tracks"));
            let frames: Vec<String> = (0..12)
                .map(|fi| {
                    nsh_icons_core::emit_compiled_svg(
                        &compiled,
                        RenderOptions {
                            time_secs: Some(anim.sample_time_for_frame(fi, 12)),
                            apply_bleed: true,
                            ..RenderOptions::default()
                        },
                    )
                })
                .collect();
            assert!(
                frames.iter().any(|f| f != &frames[0]),
                "lucide-animated/{name} produced identical frames across {:?}: {}",
                anim.spec.mode,
                frames[0]
            );
            compiled_by_name.insert(name, compiled);
        }

        let gh = &compiled_by_name["github"];
        let gh_anim = gh.anim.unwrap();
        assert!(
            gh_anim.spec.loops(),
            "github tail wag must loop indefinitely"
        );
        assert!(matches!(gh_anim.spec.mode, PlaybackMode::IntroLoop { .. }));

        let rocket = &compiled_by_name["rocket"];
        let rocket_spec = rocket.animation_spec().unwrap();
        assert!(
            (rocket_spec.duration_ms() - 12000.0).abs() < 1.0,
            "rocket reverse round-trip must preserve 12s period, got {}",
            rocket_spec.duration_ms()
        );
        let rocket_fwd = nsh_icons_core::emit_compiled_svg(
            rocket,
            RenderOptions {
                time_secs: Some(4.2),
                ..RenderOptions::default()
            },
        );
        let rocket_rev = nsh_icons_core::emit_compiled_svg(
            rocket,
            RenderOptions {
                time_secs: Some(7.8),
                ..RenderOptions::default()
            },
        );
        let rocket_tf = |s: &str| {
            s.split("transform=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or("")
                .to_owned()
        };
        let parse_matrix = |tf: &str| -> Vec<f32> {
            tf.strip_prefix("matrix(")
                .and_then(|s| s.strip_suffix(')'))
                .map(|inner| {
                    inner
                        .split(|c: char| c.is_ascii_whitespace() || c == ',')
                        .filter(|p| !p.is_empty())
                        .filter_map(|p| p.parse::<f32>().ok())
                        .collect()
                })
                .unwrap_or_default()
        };
        let fwd_tf = rocket_tf(&rocket_fwd);
        let rev_tf = rocket_tf(&rocket_rev);
        let fwd_m = parse_matrix(&fwd_tf);
        let rev_m = parse_matrix(&rev_tf);
        assert!(
            fwd_m.len() == 6
                && rev_m.len() == 6
                && fwd_m
                    .iter()
                    .zip(rev_m.iter())
                    .all(|(a, b)| (a - b).abs() <= 1e-4),
            "rocket reverse pass at 7.8s must mirror 4.2s: fwd={fwd_tf} rev={rev_tf}"
        );
    }

    #[test]
    fn every_library_has_upstream_source_and_clean_label() {
        assert_eq!(
            format_upstream_label("https://github.com/kubai087/kubai-icons/"),
            "kubai087/kubai-icons"
        );
        assert_eq!(
            format_upstream_label("https://gitlab.com/SUSE-UIUX/eos-icons"),
            "gitlab.com/SUSE-UIUX/eos-icons"
        );
        assert_eq!(
            format_upstream_label("https://www.npmjs.com/package/teenyicons"),
            "npmjs.com/package/teenyicons"
        );
        for lib in Library::all() {
            assert!(
                !lib.upstream_source().is_empty(),
                "library {} missing upstream_source",
                lib.key()
            );
            assert!(
                !lib.upstream_source_label().is_empty(),
                "library {} produced empty upstream_source_label",
                lib.key()
            );
        }
    }

    #[test]
    fn author_homepage_resolves_single_authors_and_skips_multi_author_sets() {
        let kubai = Library::by_key("kubai").expect("kubai");
        assert_eq!(author(kubai), "kubai087");
        assert_eq!(
            author_url(kubai).as_deref(),
            Some("https://github.com/kubai087")
        );

        let lucide = Library::by_key("lucide").expect("lucide");
        assert_eq!(author_url(lucide), None);

        assert_eq!(
            author_homepage("James Walsh", "https://github.com/jpswalsh/academicons").as_deref(),
            Some("https://github.com/jpswalsh")
        );
        assert_eq!(
            author_homepage(
                "GitLab Inc.",
                "https://gitlab.com/gitlab-org/gitlab-services/design.gitlab.com"
            )
            .as_deref(),
            Some("https://gitlab.com/gitlab-org")
        );
        assert_eq!(
            author_homepage("Roy Heilbron (Struq)", "https://struq.nl/iconen").as_deref(),
            Some("https://struq.nl")
        );
        assert_eq!(
            author_homepage(
                "ByteDance",
                "https://www.npmjs.com/package/@icon-park/svg/v/1.4.2"
            ),
            None
        );
        assert_eq!(
            author_homepage(
                "Alexander Madyankin and Roman Shamin",
                "https://github.com/evil-icons/evil-icons"
            ),
            None
        );
        assert_eq!(
            author_homepage(
                "Erik Flowers; icon designs originally by Lukas Bischoff",
                "https://github.com/erikflowers/weather-icons"
            ),
            None
        );
    }

    #[test]
    fn recommended_sets_lead_browse_order_without_duplicates() {
        let order = Library::browse_order();
        assert_eq!(order.len(), total_set_count());
        assert_eq!(order[0].key(), "kubai");
        assert_eq!(order[1].key(), "kubai-duotone");
        assert_eq!(order[2].key(), "kubai-line");
        for (i, &expected_key) in RECOMMENDED_KEYS.iter().enumerate() {
            assert_eq!(
                order[i].key(),
                expected_key,
                "recommended slot {i} mismatch"
            );
            assert!(order[i].is_recommended());
        }
        assert_eq!(Library::default_library().key(), RECOMMENDED_KEYS[0]);

        let kubai_prov: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../crates/nsh-icons-kubai/data/provenance.json"),
            )
            .expect("read kubai provenance"),
        )
        .expect("parse kubai provenance");
        let expected_ver = kubai_prov["version"].as_str().expect("kubai version");
        for key in ["kubai", "kubai-duotone", "kubai-line"] {
            let lib = Library::by_key(key).expect(key);
            assert_eq!(
                lib.version(),
                expected_ver,
                "{key} manifest version must match kubai provenance.json"
            );
        }
        let mut seen = std::collections::HashSet::new();
        for &lib in order {
            assert!(
                seen.insert(lib),
                "duplicate library in browse_order: {}",
                lib.key()
            );
        }
    }

    #[test]
    fn stepless_size_and_stroke_width_normalize_and_format_cleanly() {
        assert_eq!(normalize_size(4.0), SIZE_MIN);
        assert_eq!(normalize_size(24.5), 24.5);
        assert_eq!(normalize_size(37.254), 37.25);
        assert_eq!(normalize_size(999.0), SIZE_MAX);
        assert_eq!(normalize_size(f32::NAN), 32.0);

        assert_eq!(normalize_stroke_width(0.1), STROKE_MIN);
        assert_eq!(normalize_stroke_width(1.73), 1.73);
        assert_eq!(normalize_stroke_width(1.734), 1.73);
        assert_eq!(normalize_stroke_width(9.0), STROKE_MAX);
        assert_eq!(normalize_stroke_width(f32::NAN), 2.0);

        assert_eq!(format_size_display(32.0), "32");
        assert_eq!(format_size_display(24.5), "24.5");
        assert_eq!(format_size_display(37.25), "37.25");
        assert_eq!(format_stroke_display(1.0), "1.0");
        assert_eq!(format_stroke_display(1.73), "1.73");
        assert_eq!(format_stroke_display(2.2), "2.2");
        assert_eq!(format_stroke_attr(1.0), "1");
        assert_eq!(format_stroke_attr(1.73), "1.73");
        assert_eq!(format_stroke_attr(2.2), "2.2");

        let line_lib = Library::by_key("kubai-line").expect("kubai-line");
        let _ = load_index_sync(line_lib.0);
        let item = Item {
            library: line_lib,
            index: 0,
        };
        let opts = Options {
            size: normalize_size(24.5),
            stroke_width: normalize_stroke_width(1.73),
            ..Options::default()
        };
        let tsx = snippet(item, opts, true, false, SnippetKind::Tsx);
        let rust = snippet(item, opts, true, false, SnippetKind::Rust);
        assert!(tsx.contains("size={24.5}"), "tsx: {tsx}");
        assert!(tsx.contains("strokeWidth={1.73}"), "tsx: {tsx}");
        assert!(rust.contains("stroke_width: 1.73,"), "rust: {rust}");
        assert!(rust.contains(".size(px(24.5))"), "rust: {rust}");

        let lucide = Library::by_key("lucide").expect("lucide");
        let _ = load_index_sync(lucide.0);
        let lucide_item = Item {
            library: lucide,
            index: 0,
        };
        let lucide_opts = Options {
            size: normalize_size(37.25),
            stroke_width: normalize_stroke_width(1.73),
            color: Some(InkColor::from_rgb([0x25, 0x63, 0xeb])),
            ..Options::default()
        };
        let lucide_tsx = snippet(lucide_item, lucide_opts, true, false, SnippetKind::Tsx);
        let lucide_rust = snippet(lucide_item, lucide_opts, true, false, SnippetKind::Rust);
        assert!(
            lucide_tsx.contains("size={37.25}"),
            "lucide tsx: {lucide_tsx}"
        );
        assert!(
            lucide_tsx.contains("strokeWidth={1.73}"),
            "lucide tsx: {lucide_tsx}"
        );
        assert!(
            lucide_rust.contains("use nsh_icons_core::{icon_with_stroke, Rgb};"),
            "lucide rust: {lucide_rust}"
        );
        assert!(
            lucide_rust.contains(
                "icon_with_stroke(glyph, Some(Rgb::new(37, 99, 235)), 1.73).size(px(37.25))"
            ),
            "lucide rust: {lucide_rust}"
        );

        // Regression for A2: masked/filtered static publisher icons must generate `render_icon*`.
        let masked_default = snippet(
            lucide_item,
            Options {
                size: 24.0,
                motion: false,
                ..Options::default()
            },
            true,
            true,
            SnippetKind::Rust,
        );
        assert!(
            masked_default.contains("use nsh_icons_core::render_icon;")
                && masked_default.contains("render_icon(glyph, None, 24.0)"),
            "masked default rust: {masked_default}"
        );
        let masked_stroke = snippet(lucide_item, lucide_opts, true, true, SnippetKind::Rust);
        assert!(
            masked_stroke.contains("use nsh_icons_core::{Rgb, render_icon_with_stroke};")
                && masked_stroke.contains(
                    "render_icon_with_stroke(glyph, Some(Rgb::new(37, 99, 235)), 1.73, 37.25)"
                ),
            "masked custom stroke rust: {masked_stroke}"
        );

        // Kubai Line Style Engine snippet variants: preset, continuous slider, and 4-axis custom.
        let crisp_opts = Options {
            line_shape: KubaiLineShape::CRISP,
            ..Options::default()
        };
        let crisp_tsx = snippet(item, crisp_opts, true, false, SnippetKind::Tsx);
        let crisp_rust = snippet(item, crisp_opts, true, false, SnippetKind::Rust);
        assert!(
            crisp_tsx.contains("shape=\"crisp\""),
            "crisp tsx: {crisp_tsx}"
        );
        assert!(
            crisp_rust.contains("shape: LineShape::CRISP,") && crisp_rust.contains("LineShape"),
            "crisp rust: {crisp_rust}"
        );

        let mid_opts = Options {
            line_shape: KubaiLineShape::from_slider(50.0),
            ..Options::default()
        };
        let mid_tsx = snippet(item, mid_opts, true, false, SnippetKind::Tsx);
        let mid_rust = snippet(item, mid_opts, true, false, SnippetKind::Rust);
        assert!(mid_tsx.contains("shape=\"50\""), "mid tsx: {mid_tsx}");
        assert!(
            mid_rust.contains("shape: LineShape::from_slider(50.0),"),
            "mid rust: {mid_rust}"
        );

        let custom_opts = Options {
            line_shape: KubaiLineShape::new(0.35, 0.75, 0.25, KubaiLineCap::Flat),
            ..Options::default()
        };
        let custom_tsx = snippet(item, custom_opts, true, false, SnippetKind::Tsx);
        let custom_rust = snippet(item, custom_opts, true, false, SnippetKind::Rust);
        assert!(
            custom_tsx.contains("corners={35}")
                && custom_tsx.contains("curves={75}")
                && custom_tsx.contains("spacing={25}")
                && custom_tsx.contains("lineEnds=\"flat\""),
            "custom tsx: {custom_tsx}"
        );
        assert!(
            custom_rust.contains("shape: LineShape::new(0.35, 0.75, 0.25, LineCap::Flat),"),
            "custom rust: {custom_rust}"
        );

        let milli_shape = KubaiLineShape {
            cap: KubaiLineCap::Flat,
            ..KubaiLineShape::from_slider(10.0)
        };
        let milli_opts = Options {
            line_shape: milli_shape,
            ..Options::default()
        };
        let milli_tsx = snippet(item, milli_opts, true, false, SnippetKind::Tsx);
        let milli_rust = snippet(item, milli_opts, true, false, SnippetKind::Rust);
        assert!(
            milli_tsx.contains("corners={93.9}")
                && milli_tsx.contains("curves={84.8}")
                && milli_tsx.contains("spacing={100}")
                && milli_tsx.contains("lineEnds=\"flat\""),
            "milli tsx: {milli_tsx}"
        );
        assert!(
            milli_rust.contains("shape: LineShape::new(0.939, 0.848, 1.0, LineCap::Flat),"),
            "milli rust: {milli_rust}"
        );
    }
}
