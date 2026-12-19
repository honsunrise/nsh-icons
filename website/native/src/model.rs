//! Lazy-loaded icon catalog model, collection-scoped search, universal native
//! animation helpers, and reproducible TSX / Rust / CLI snippets.

use std::sync::{Arc, LazyLock};

use crate::{
    search,
    store::{CollectionEntry, CollectionKind, MANIFEST, PackIndex, StoreSignals, cached_index, inflate_utf8},
};
use nsh_core::{element::ImageSrc, prelude::*};
use nsh_icons_core::{
    Rgb as CoreRgb,
    animation::{
        AnimationSpec, Easing, PlaybackHooks, PlaybackMode, PlaybackOptions, RepeatMode,
        animated_frames_with_hooks, animated_svg_with_hooks, scrub_frames_with_raster, scrub_svg,
    },
    svg_anim,
};
use nsh_icons_kubai::{
    IconStyle as KubaiStyle, Rgb as KubaiRgb, Variant as KubaiVariantReal,
    duotone::IconStyle as KubaiDuotoneStyle,
    line::{IconStyle as KubaiLineStyle, Variant as KubaiLineVariantReal},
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
    if license.len() > 48
        || license_has_token(license, "NC")
        || license_has_token(license, "ND")
    {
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
    let attribution = !(trimmed.eq_ignore_ascii_case("CC0-1.0")
        || trimmed.eq_ignore_ascii_case("Unlicense"));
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
    static TOTAL: LazyLock<usize> =
        LazyLock::new(|| MANIFEST.iter().map(|c| c.count).sum());
    *TOTAL
}

/// Compact handle to one icon in any shipped library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    pub library: Library,
    pub index: u32,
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

    pub const fn key(self) -> (Library, u32) {
        (self.library, self.index)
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

    pub fn is_preview_ready(self, store: StoreSignals, motion: bool) -> bool {
        let Some(idx) = store.get_or_fetch_index(self.library.0) else {
            return false;
        };
        let Some(&rec) = idx.records.get(self.index as usize) else {
            return false;
        };
        if store.get_or_fetch_chunk(self.library.0, rec.chunk_id).is_none() {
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
    pub fn render_static(
        self,
        store: StoreSignals,
        style: PreviewStyle,
    ) -> Option<(String, bool)> {
        let idx = store.get_or_fetch_index(self.library.0)?;
        let rec = *idx.records.get(self.index as usize)?;
        let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
        let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];

        match self.library.kind() {
            CollectionKind::KubaiLayered => {
                let kubai_style = style.kubai_style();
                let svg =
                    nsh_icons_kubai::render_layered_template(raw_slice, kubai_style, idx.tone(self.index));
                Some((svg, true))
            }
            CollectionKind::KubaiDuotone => {
                let json = inflate_utf8(raw_slice).ok()?;
                let duotone_style = style.kubai_duotone_style();
                let svg =
                    nsh_icons_kubai::duotone::render_record_json(&json, duotone_style, idx.tone(self.index));
                Some((svg, true))
            }
            CollectionKind::KubaiLine => {
                let json = inflate_utf8(raw_slice).ok()?;
                let line_style = style.kubai_line_style();
                let svg =
                    nsh_icons_kubai::line::render_record_json(&json, line_style, idx.tone(self.index));
                Some((svg, true))
            }
            CollectionKind::Publisher => {
                let raw_svg = if rec.is_animated() {
                    inflate_utf8(raw_slice).ok()
                } else {
                    None
                };
                let slice = if rec.static_len > 0 {
                    &chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize]
                } else {
                    raw_slice
                };
                let svg = raw_svg
                    .as_deref()
                    .and_then(|raw| svg_anim::sample_static_pose(raw, None))
                    .or_else(|| inflate_utf8(slice).ok())?;
                let svg = nsh_icons_core::ensure_view_box(&svg);
                let has_color = nsh_icons_core::supports_color_adaptive(&svg);
                let allows_color = has_color && !license_has_token(license_expression(self), "ND");
                let mut final_svg = match (allows_color, style.ink) {
                    (true, Some([r, g, b])) => {
                        nsh_icons_core::recolor_adaptive(&svg, CoreRgb::new(r, g, b))
                    }
                    _ => svg,
                };
                if self.library.supports_stroke_width()
                    && (style.stroke_width - 2.0).abs() > 0.005
                    && let Some(updated) = nsh_icons_core::with_stroke_width(
                        &final_svg,
                        normalize_stroke_width(style.stroke_width),
                    )
                {
                    final_svg = updated;
                }
                Some((final_svg, allows_color))
            }
        }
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
                let json = inflate_utf8(raw_slice).ok()?;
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
                let json = inflate_utf8(raw_slice).ok()?;
                let loops = rec.loops();
                let duration_ms = nsh_icons_kubai::line::record_duration_ms(
                    &json,
                    KubaiLineVariantReal::Outline,
                ) as f32;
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
                let raw_svg = inflate_utf8(raw_slice).ok()?;
                svg_anim::inspect_svg_animation(&raw_svg)
            }
        }
    }

    /// Builds a hover-driven animated view with lifecycle [`PlaybackHooks`] so the grid can
    /// keep its static thumbnail visible until the first animated frame decodes and unmount
    /// the player once reverse playback settles back to rest.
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
            style,
            PlaybackDriver::Active(active.into_reactive(), Some(hooks)),
        )
    }

    /// Builds a scrubbable, timeline-driven animated view for the specimen inspector light table.
    pub fn inspector_scrub_view(
        self,
        store: StoreSignals,
        style: PreviewStyle,
        playing: Signal<bool>,
        current_frame: Signal<usize>,
        playback: impl IntoReactive<PlaybackOptions>,
        play_trigger: impl IntoReactive<u64>,
    ) -> Option<View> {
        self.build_animated_view(
            store,
            style,
            PlaybackDriver::Scrub {
                playing,
                current_frame,
                options: playback.into_reactive(),
                play_trigger: play_trigger.into_reactive(),
            },
        )
    }

    fn build_animated_view(
        self,
        store: StoreSignals,
        style: PreviewStyle,
        driver: PlaybackDriver,
    ) -> Option<View> {
        let idx = store.get_or_fetch_index(self.library.0)?;
        let rec = *idx.records.get(self.index as usize)?;
        if !rec.is_animated() {
            return None;
        }
        let chunk = store.get_or_fetch_chunk(self.library.0, rec.chunk_id)?;
        let raw_slice = &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize];

        match self.library.kind() {
            CollectionKind::KubaiLayered => {
                let mref = *idx.motion.get(self.index as usize)?;
                let mchunk = store.get_or_fetch_motion_chunk(self.library.0, mref.chunk_id)?;
                let motion_bytes =
                    mchunk[mref.off as usize..(mref.off + mref.len) as usize].to_vec();
                let kubai_style = style.kubai_style();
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
                    let motion = nsh_icons_kubai::render_layered_motion(
                        &motion_bytes,
                        kubai_style,
                        tone.as_deref(),
                    );
                    let mut out: Vec<ImageSrc> = motion
                        .forward
                        .iter()
                        .map(|svg| ImageSrc::svg_markup(svg))
                        .collect();
                    if let Some(reverse) = motion.reverse {
                        out.extend(reverse.iter().map(|svg| ImageSrc::svg_markup(svg)));
                    }
                    out
                };
                Some(driver.drive_frames(initial, raster, spec, build))
            }
            CollectionKind::KubaiDuotone => {
                let json = inflate_utf8(raw_slice).ok()?;
                let duotone_style = style.kubai_duotone_style();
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
                    nsh_icons_kubai::duotone::frames_record_json(
                        &json,
                        duotone_style,
                        tone.as_deref(),
                    )
                    .into_iter()
                    .map(|svg| ImageSrc::svg_markup(&svg))
                    .collect()
                };
                Some(driver.drive_frames(initial, raster, spec, build))
            }
            CollectionKind::KubaiLine => {
                let json = inflate_utf8(raw_slice).ok()?;
                let line_style = style.kubai_line_style();
                let tone = idx.tone(self.index).map(str::to_owned);
                let loops = rec.loops();
                let duration_ms =
                    nsh_icons_kubai::line::record_duration_ms(&json, line_style.variant) as f32;
                let rest_svg = nsh_icons_kubai::line::render_record_json(
                    &json,
                    line_style,
                    tone.as_deref(),
                );
                let raster = nsh_icons_core::needs_raster_supersample(&rest_svg)
                    || nsh_icons_kubai::line::record_uses_mask_for_variant(
                        &json,
                        line_style.variant,
                    );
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
                    nsh_icons_kubai::line::frames_record_json(
                        &json,
                        line_style,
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
                let raw_svg = inflate_utf8(raw_slice).ok()?;
                let static_svg = svg_anim::sample_static_pose(&raw_svg, None).or_else(|| {
                    if rec.static_len > 0 {
                        let s_slice = &chunk
                            [rec.static_off as usize..(rec.static_off + rec.static_len) as usize];
                        inflate_utf8(s_slice).ok()
                    } else {
                        Some(raw_svg.clone())
                    }
                })?;
                let static_svg = nsh_icons_core::ensure_view_box(&static_svg);
                let allows_color = !license_has_token(license_expression(self), "ND");
                let rgb = if allows_color {
                    style.ink.map(|[r, g, b]| CoreRgb::new(r, g, b))
                } else {
                    None
                };
                Some(driver.drive_svg(raw_svg, static_svg, rgb))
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
            } => scrub_frames_with_raster(
                initial,
                raster,
                spec,
                build,
                playing,
                current_frame,
                options,
                play_trigger,
            ),
        }
    }

    fn drive_svg(self, raw_svg: String, static_svg: String, color: Option<CoreRgb>) -> View {
        match self {
            Self::Active(active, hooks) => {
                animated_svg_with_hooks(raw_svg, static_svg, color, active, hooks)
            }
            Self::Scrub {
                playing,
                current_frame,
                options,
                play_trigger,
            } => scrub_svg(
                raw_svg,
                static_svg,
                color,
                playing,
                current_frame,
                options,
                play_trigger,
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
    pub background: [u8; 3],
}

impl PreviewStyle {
    pub fn grid(ink: [u8; 3], dark_mode: bool) -> Self {
        Self {
            kubai_accent: None,
            ink: Some(ink),
            stroke_width: 2.0,
            variant: KubaiVariant::Color,
            line_variant: KubaiLineVariant::Outline,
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
    Accent { name: "Blue", name_key: "inspector.color.blue", hex: "#2563eb", rgb: [0x25, 0x63, 0xeb] },
    Accent { name: "Ink", name_key: "inspector.color.ink", hex: "#18181b", rgb: [0x18, 0x18, 0x1b] },
    Accent { name: "Indigo", name_key: "inspector.color.indigo", hex: "#4f46e5", rgb: [0x4f, 0x46, 0xe5] },
    Accent { name: "Violet", name_key: "inspector.color.violet", hex: "#7c3aed", rgb: [0x7c, 0x3a, 0xed] },
    Accent { name: "Emerald", name_key: "inspector.color.emerald", hex: "#059669", rgb: [0x05, 0x96, 0x69] },
    Accent { name: "Amber", name_key: "inspector.color.amber", hex: "#d97706", rgb: [0xd9, 0x77, 0x06] },
    Accent { name: "Rose", name_key: "inspector.color.rose", hex: "#e11d48", rgb: [0xe1, 0x1d, 0x48] },
    Accent { name: "Slate", name_key: "inspector.color.slate", hex: "#64748b", rgb: [0x64, 0x74, 0x8b] },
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
        ACCENTS.iter().copied().find(|accent| accent.rgb == self.rgb)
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

/// Returns true when fixed-paint SVG markup renders exclusively white visible artwork
/// (e.g. `SVG Loaders` authored with `stroke="#fff"` / `fill="#fff"` for dark surfaces).
pub fn is_white_only_svg(markup: &str) -> bool {
    nsh_icons_core::is_white_only_svg(markup)
}

/// Chooses whether the specimen light-table stage should use a dark backing so
/// the rendered artwork always maintains strong contrast against its mat.
pub fn preview_stage_is_dark(
    color: Option<InkColor>,
    ui_dark: bool,
    supports_color: bool,
) -> bool {
    if !supports_color {
        return false;
    }
    let Some(color) = color else {
        return ui_dark;
    };
    let lum = color.relative_luminance();
    if ui_dark {
        lum >= 0.08
    } else {
        lum > 0.78
    }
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
        CollectionKind::KubaiLayered
        | CollectionKind::KubaiDuotone
        | CollectionKind::KubaiLine => true,
        CollectionKind::Publisher => item
            .render_static(store, PreviewStyle::probe())
            .map_or(!item.library.entry().palette, |(_, supports)| supports),
    }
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
        out.push_str(&format!(" speed={{{:.2}}}", playback.speed).replace(".00}", "}").replace("0}", "}"));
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
pub fn snippet(item: Item, options: Options, supports_color: bool, kind: SnippetKind) -> String {
    let explicit_color = if supports_color { options.color() } else { None };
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
                     \x20 variant=\"{variant}\"{stroke}{color_line}{animated}\n\
                     />\n"
                )
            }
            CollectionKind::Publisher => {
                let stroke_attr = if lib.supports_stroke_width()
                    && (options.stroke_width - 2.0).abs() > 0.005
                {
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
                let rgb_import = if explicit_color.is_some() { ", Rgb" } else { "" };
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
                let rgb_import = if explicit_color.is_some() { ", Rgb" } else { "" };
                let stroke_rust = format_stroke_display(options.stroke_width);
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
            let fn_name = if options.motion { "hover_icon" } else { "icon_with" };
            let rgb_import = if explicit_color.is_some() { ", Rgb" } else { "" };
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
            let fn_name = if options.motion { "hover_icon" } else { "icon_with" };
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
            let fn_name = if options.motion { "hover_icon" } else { "icon_with" };
            let (import_line, color_line) = match explicit_color {
                Some(c) => {
                    let [r, g, b] = c.rgb;
                    (
                        "use nsh_icons_kubai::{Rgb, line::{self, Icon, IconStyle, Variant}};",
                        format!("\n    color: Rgb::new({r}, {g}, {b}),"),
                    )
                }
                None => (
                    "use nsh_icons_kubai::line::{self, Icon, IconStyle, Variant};",
                    String::new(),
                ),
            };
            format!(
                "use nsh_core::prelude::*;\n\
                 {import_line}\n\
                 \n\
                 let style = IconStyle {{{color_line}\n\
                 \x20   stroke_width: {},\n\
                 \x20   variant: Variant::{line_variant:?},\n\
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

            // For animated publisher sets, verify native SMIL/CSS frame sampling produces valid resvg trees.
            if lib.kind() == CollectionKind::Publisher {
                if let Some((i, rec)) = idx
                    .records
                    .iter()
                    .enumerate()
                    .find(|(_, r)| r.is_animated())
                {
                    let c = load_chunk_sync(lib.0, false, rec.chunk_id);
                    let raw_svg = inflate_utf8(&c[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                        .expect("valid utf8 svg");
                    let spec = svg_anim::inspect_svg_animation(&raw_svg)
                        .unwrap_or_else(|| panic!("{key}/{} should have animation spec", idx.name(i as u32)));
                    let frames = svg_anim::sample_svg_frames(&raw_svg, 4, Some(CoreRgb::new(0xb8, 0x4a, 0x27)));
                    assert_eq!(frames.len(), 4);
                    let mid = &frames[2];
                    let tree = resvg::usvg::Tree::from_str(
                        mid,
                        &resvg::usvg::Options::default(),
                        &resvg::usvg::Resolvers::default(),
                    )
                        .unwrap_or_else(|e| panic!("{key}/{} frame failed resvg parse: {e}\n{mid}", idx.name(i as u32)));
                    assert!(tree.size().width() > 0.0 && tree.size().height() > 0.0);
                    assert!(spec.duration_ms() >= 100.0);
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
        assert_eq!(grid_style.kubai_duotone_style(), KubaiDuotoneStyle::default());
        assert_eq!(grid_style.kubai_line_style().color, KubaiRgb::new(0x1c, 0x19, 0x17));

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
            assert!(rec.is_animated(), "{set_key}/{icon_name} must be flagged animated");
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let raw_svg =
                inflate_utf8(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                    .expect("valid utf8");
            assert!(
                svg_anim::inspect_svg_animation(&raw_svg).is_some(),
                "{set_key}/{icon_name} must produce an AnimationSpec"
            );
            let frames =
                svg_anim::sample_svg_frames(&raw_svg, 9, Some(CoreRgb::new(0x1c, 0x19, 0x17)));
            let uniq: HashSet<u64> = frames.iter().map(|f| raster_hash(f)).collect();
            assert!(
                uniq.len() >= 2,
                "{set_key}/{icon_name} rendered identical pixels across all sampled frames"
            );
        }

        // Targeted contract assertions for R3–R8 across real published packs:
        let load_raw_and_static = |set_key: &str, icon_name: &str| -> (String, String) {
            let lib = Library::all().find(|l| l.key() == set_key).unwrap();
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .unwrap();
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let raw = inflate_utf8(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize]).unwrap();
            let still = inflate_utf8(&chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize]).unwrap();
            (raw, still)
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
            let (raw, _) = load_raw_and_static("svg-spinners", spinner);
            let spec = svg_anim::inspect_svg_animation(&raw).unwrap();
            assert!(spec.loops(), "svg-spinners/{spinner} must be classified as Loop");
        }

        // R4: Delayed `both` accent strokes in struq/adjust-draw must stay hidden at t=0.0.
        let (struq_raw, _) = load_raw_and_static("struq", "adjust-draw");
        let struq_t0 = svg_anim::sample_svg_at(&struq_raw, 0.0, None);
        assert_eq!(
            struq_t0.matches("opacity=\"0\"").count(),
            6,
            "all 6 lines in struq/adjust-draw must start at opacity=0 at t=0: {struq_t0}"
        );

        // R5: animateicons/activity static pose must stay solid while animated frames use dasharray.
        let (act_raw, act_static) = load_raw_and_static("animateicons", "activity");
        assert!(
            !act_static.contains("stroke-dasharray=\"60 120\""),
            "activity static pose must not be dashed: {act_static}"
        );
        let act_anim = svg_anim::sample_svg_frames(&act_raw, 5, None);
        assert!(act_anim[2].contains("stroke-dasharray=\"60 120\""));

        // R6: lucide-animated/battery-full fades all 3 bars out together by t=0.4s.
        let (bat_raw, _) = load_raw_and_static("lucide-animated", "battery-full");
        let bat_t04 = svg_anim::sample_svg_at(&bat_raw, 0.4, None);
        let faded_bars = bat_t04
            .split("opacity=\"")
            .skip(1)
            .filter_map(|part| part.split('"').next()?.parse::<f32>().ok())
            .filter(|&op| op < 0.01)
            .count();
        assert_eq!(
            faded_bars, 3,
            "all 3 battery bars must be faded out at t=0.4s: {bat_t04}"
        );

        // R7: lucide-animated/construction stripes must loop indefinitely.
        let (con_raw, _) = load_raw_and_static("lucide-animated", "construction");
        let con_spec = svg_anim::inspect_svg_animation(&con_raw).unwrap();
        assert!(con_spec.loops(), "lucide-animated/construction must loop");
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
        let default_tsx = snippet(item, Options::default(), true, SnippetKind::Tsx);
        assert!(
            !default_tsx.contains("color="),
            "Original (default) TSX snippet must omit explicit color attr: {default_tsx}"
        );
        assert!(
            default_tsx.contains("import { icon } from \"nsh-icons-lucide\";"),
            "Lucide TSX snippet should use unified icon() helper: {default_tsx}"
        );
        let default_rust = snippet(item, Options::default(), true, SnippetKind::Rust);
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
        let kubai_tsx = snippet(kubai_item, Options::default(), true, SnippetKind::Tsx);
        assert!(
            !kubai_tsx.contains("accent="),
            "Original Kubai TSX snippet must omit accent override: {kubai_tsx}"
        );
        let kubai_rust = snippet(kubai_item, Options::default(), true, SnippetKind::Rust);
        assert!(
            !kubai_rust.contains("Rgb::new"),
            "Original Kubai Rust snippet must omit Rgb override: {kubai_rust}"
        );

        let opts = Options {
            color: Some(custom),
            ..Options::default()
        };
        let tsx = snippet(item, opts, true, SnippetKind::Tsx);
        assert!(
            tsx.contains("color=\"#ff5500\""),
            "TSX snippet missing custom hex: {tsx}"
        );
        let rust = snippet(item, opts, true, SnippetKind::Rust);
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
        let load_raw = |name: &str| -> String {
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == name)
                .unwrap_or_else(|| panic!("missing svg-spinners/{name}"));
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            inflate_utf8(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                .expect("utf8 svg")
        };

        // 1. clock, dot-revolve & ring-resize must rotate around viewBox center (12, 12)
        //    and strip `transform-origin` from `<style>` so browsers never double-apply it.
        for name in ["clock", "dot-revolve", "ring-resize"] {
            let raw = load_raw(name);
            let frame = svg_anim::sample_svg_at(&raw, 0.375, None);
            assert!(
                frame.contains("translate(12 12)"),
                "svg-spinners/{name} must orbit (12, 12): {frame}"
            );
            assert!(
                !frame.contains("transform-origin"),
                "svg-spinners/{name} leaked CSS transform-origin (causes double-origin shift in browsers): {frame}"
            );
            assert!(
                !frame.contains("translate(12 2.5)") && !frame.contains("translate(12 9.5)"),
                "svg-spinners/{name} used wrong element center: {frame}"
            );
        }
        let rr_frame = svg_anim::sample_svg_at(&load_raw("ring-resize"), 0.5, None);
        assert!(
            rr_frame.contains("stroke-linecap:round") && rr_frame.contains("stroke-dasharray="),
            "ring-resize must keep stroke-linecap and animate stroke-dasharray: {rr_frame}"
        );

        // 2. pulse interpolates `r: 0` -> `r: 11px` smoothly without px unit leak.
        let pulse_mid = svg_anim::sample_svg_at(&load_raw("pulse"), 0.6, None);
        assert!(!pulse_mid.contains("px"), "pulse leaked px unit: {pulse_mid}");
        assert!(
            !pulse_mid.contains("r=\"0\"") && !pulse_mid.contains("r=\"11\""),
            "pulse must interpolate intermediate radius: {pulse_mid}"
        );

        // 3. 3-dots-bounce interpolates translate(0) -> translateY(-6px) smoothly with no timing attr leak.
        let bounce = svg_anim::sample_svg_at(&load_raw("3-dots-bounce"), 0.15, None);
        assert!(!bounce.contains("animation-timing-function"), "{bounce}");
        assert!(
            bounce.contains("translate(0 -") && !bounce.contains("translate(0 -6)"),
            "3-dots-bounce must interpolate smoothly: {bounce}"
        );

        // 4. ring-resize combines 2s + 1.5s into seamless 6000ms loop.
        let rr_spec = svg_anim::inspect_svg_animation(&load_raw("ring-resize")).unwrap();
        assert!((rr_spec.duration_ms() - 6000.0).abs() < 1.0);

        // 5. Looping spinners produce representative non-degenerate still poses for grid thumbnails.
        let move_pose = svg_anim::sample_static_pose(&load_raw("3-dots-move"), None)
            .expect("3-dots-move still pose");
        assert!(
            move_pose.matches("cx=\"").count() >= 3 && move_pose.matches("cx=\"4\"").count() < 4,
            "3-dots-move still pose should spread dots across viewBox: {move_pose}"
        );
        let rr_pose = svg_anim::sample_static_pose(&load_raw("ring-resize"), None)
            .expect("ring-resize still pose");
        assert!(
            rr_pose.contains("stroke-dasharray=") && !rr_pose.contains("transform-origin"),
            "ring-resize still pose must show arc gap without CSS transform-origin: {rr_pose}"
        );
        let wave_pose = svg_anim::sample_static_pose(&load_raw("blocks-wave"), None)
            .expect("blocks-wave still pose");
        assert!(
            wave_pose.matches("width=\"7.33\"").count() < 9,
            "blocks-wave still pose should show shrinking wave blocks, not a solid square: {wave_pose}"
        );
    }

    #[test]
    fn static_poses_never_clip_resting_animations_and_ensure_viewbox() {
        // 1. lucide-animated/angry and animateicons/circle rest at scale(1 1), not oversized/squashed peaks.
        for (key, icon_name) in [("lucide-animated", "angry"), ("animateicons", "circle")] {
            let lib = Library::all().find(|l| l.key() == key).expect(key);
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .expect(icon_name);
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let st = inflate_utf8(
                &chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize],
            )
            .expect("utf8 static svg");
            assert!(
                !st.contains("scale(1.2") && !st.contains("scale(1.08"),
                "{key}/{icon_name} static pose must not freeze oversized/squashed peak: {st}"
            );
            assert!(
                st.contains("scale(1 1)"),
                "{key}/{icon_name} static pose should rest at scale(1 1): {st}"
            );
        }

        // 2. Icons missing upstream viewBox (e.g. file-icons 512px, bx 24px) receive viewBox from dimensions.
        for (key, icon_name, expected_vb) in [
            ("file-icons", "1-c", "viewBox=\"0 0 512 512\""),
            ("bx", "8-ball", "viewBox=\"0 0 24 24\""),
        ] {
            let lib = Library::all().find(|l| l.key() == key).expect(key);
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .expect(icon_name);
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let raw = inflate_utf8(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                .expect("utf8 raw svg");
            let normalized = nsh_icons_core::ensure_view_box(&raw);
            assert!(
                normalized.contains(expected_vb),
                "{key}/{icon_name} missing normalized viewBox ({expected_vb}): {normalized}"
            );
        }

        // 3. svg-loaders/rings static pose keeps visible stroke-width (not 0).
        let loaders = Library::all().find(|l| l.key() == "svg-loaders").expect("svg-loaders");
        let idx = load_index_sync(loaders.0);
        let pos = (0..idx.records.len())
            .find(|&i| idx.name(i as u32) == "rings")
            .expect("rings");
        let rec = idx.records[pos];
        let chunk = load_chunk_sync(loaders.0, false, rec.chunk_id);
        let st = inflate_utf8(
            &chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize],
        )
        .expect("utf8 static svg");
        assert!(!st.contains("stroke-width=\"0\""), "svg-loaders/rings hid stroke: {st}");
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
                let raw = inflate_utf8(raw_slice).expect("utf8 raw");
                let static_fallback = if rec.static_len > 0 {
                    inflate_utf8(
                        &chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize],
                    )
                    .expect("utf8 static")
                } else {
                    raw.clone()
                };
                let sampled = svg_anim::sample_static_pose(&raw, None);
                let used_sampled = sampled.is_some();
                let svg = sampled.unwrap_or_else(|| static_fallback.clone());
                let svg = nsh_icons_core::ensure_view_box(&svg);
                let raster_px = |markup: &str| -> Option<usize> {
                    let colored = nsh_icons_core::recolor_adaptive(
                        markup,
                        CoreRgb::new(0x11, 0x11, 0x14),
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
                let Some(visible_px) = raster_px(&svg) else {
                    blank.push((lib.key().to_owned(), idx.name(i as u32).to_owned(), used_sampled, 0usize, 0usize, "parse_err"));
                    continue;
                };
                if visible_px == 0 {
                    // Upstream `heroicons-animated@8cbdcf9d` ships 7 SVG files containing only
                    // empty `<path />` tags with no `d` attribute; allowlist only those exact
                    // upstream-empty icons while failing on any other blank static preview.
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
                            used_sampled,
                            0,
                            0,
                            "blank",
                        ));
                    }
                    continue;
                }
                if visible_px < 160 {
                    let frames = svg_anim::sample_svg_frames(&raw, 6, None);
                    let parsed_frames: Vec<usize> =
                        frames.iter().filter_map(|f| raster_px(f)).collect();
                    if !frames.is_empty() && parsed_frames.is_empty() {
                        blank.push((
                            lib.key().to_owned(),
                            idx.name(i as u32).to_owned(),
                            used_sampled,
                            visible_px,
                            0,
                            "frames_parse_err",
                        ));
                        continue;
                    }
                    let max_frame_px = parsed_frames.into_iter().max().unwrap_or(0);
                    // Lucide `signal-zero` and `wifi-zero` are intentionally a single 4px base dot at rest
                    // whose hover-only ghost bars pulse (`opacity: 0 -> 0.5 -> 0`) exclusively during motion.
                    let known_rest_hidden_accent = lib.key() == "animateicons"
                        && matches!(idx.name(i as u32), "signal-zero" | "wifi-zero");
                    if !known_rest_hidden_accent && max_frame_px > 0 && visible_px * 3 < max_frame_px {
                        blank.push((
                            lib.key().to_owned(),
                            idx.name(i as u32).to_owned(),
                            used_sampled,
                            visible_px,
                            max_frame_px,
                            "sparse",
                        ));
                    }
                }
            }
        }
        eprintln!("Checked {total_checked} animated publisher icons; blank count = {}", blank.len());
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
        let load = |prefix: &str, icon_name: &str| -> (String, String) {
            let lib = Library::all()
                .find(|l| l.key() == prefix)
                .unwrap_or_else(|| panic!("{prefix} missing"));
            let idx = load_index_sync(lib.0);
            let pos = (0..idx.records.len())
                .find(|&i| idx.name(i as u32) == icon_name)
                .unwrap_or_else(|| panic!("{prefix}/{icon_name} missing"));
            let rec = idx.records[pos];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let raw = inflate_utf8(
                &chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize],
            )
            .expect("raw utf8");
            let st = if rec.static_len > 0 {
                inflate_utf8(
                    &chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize],
                )
                .expect("static utf8")
            } else {
                raw.clone()
            };
            (raw, st)
        };

        let (bishop_raw, _) = load("lucide-animated", "chess-bishop");
        assert!(bishop_raw.contains("calcMode=\"spline\""), "chess-bishop must keep easeInOut spline");
        let (_, bishop_bleed) = svg_anim::sample_svg_frames_with_bleed(&bishop_raw, 48, None);
        assert!(
            bishop_bleed > 0.25 && bishop_bleed <= 0.55,
            "chess-bishop must expand bleed above 0.25 to avoid clipping, got {bishop_bleed}"
        );

        let (plane_raw, plane_static) = load("lucide-animated", "airplane");
        assert_eq!(
            plane_static.matches("<line ").count(),
            3,
            "airplane has 3 speed lines"
        );
        assert_eq!(
            plane_static.matches("opacity=\"0\"").count(),
            3,
            "airplane speed lines must stay hidden in static_svg: {plane_static}"
        );
        let plane_t0 = svg_anim::sample_svg_at(&plane_raw, 0.0, None);
        assert_eq!(
            plane_t0.matches("opacity=\"0\"").count(),
            3,
            "airplane speed lines must stay hidden before delay at t=0: {plane_t0}"
        );
        let plane_mid = svg_anim::sample_svg_at(&plane_raw, 0.55, None);
        assert!(
            plane_mid.contains("opacity=\"1\""),
            "airplane speed lines must reveal during flight: {plane_mid}"
        );

        let (_, cloud_static) = load("line-md", "cloud-alt-off-filled");
        assert!(nsh_icons_core::needs_raster_supersample(&cloud_static));
    }

    #[test]
    fn lucide_animated_all_469_icons_animate_and_key_choreographies_match_upstream() {
        let lib = Library::all()
            .find(|l| l.key() == "lucide-animated")
            .expect("lucide-animated pack missing");
        let idx = load_index_sync(lib.0);
        assert!(idx.records.len() >= 469, "expected at least 469 lucide-animated icons");

        let mut raw_by_name = std::collections::HashMap::with_capacity(idx.records.len());
        let mut static_by_name = std::collections::HashMap::with_capacity(idx.records.len());
        for i in 0..idx.records.len() {
            let name = idx.name(i as u32).to_owned();
            let rec = idx.records[i];
            let chunk = load_chunk_sync(lib.0, false, rec.chunk_id);
            let raw = inflate_utf8(&chunk[rec.raw_off as usize..(rec.raw_off + rec.raw_len) as usize])
                .unwrap_or_else(|e| panic!("lucide-animated/{name} raw decode: {e}"));
            let st = if rec.static_len > 0 {
                inflate_utf8(
                    &chunk[rec.static_off as usize..(rec.static_off + rec.static_len) as usize],
                )
                .unwrap_or_else(|e| panic!("lucide-animated/{name} static decode: {e}"))
            } else {
                raw.clone()
            };

            let spec = svg_anim::inspect_svg_animation(&raw)
                .unwrap_or_else(|| panic!("lucide-animated/{name} has no animated tracks"));
            let (frames, _) = svg_anim::sample_svg_frames_with_bleed(&raw, 12, None);
            assert!(
                frames.iter().any(|f| f != &frames[0]),
                "lucide-animated/{name} produced identical frames across {:?}: {}",
                spec.mode,
                frames[0]
            );
            raw_by_name.insert(name.clone(), raw);
            static_by_name.insert(name, st);
        }

        // Spot-check fixed choreographies at real timestamps.
        let chart_end = svg_anim::sample_svg_at(&raw_by_name["chart-bar-increasing"], 1.0, None);
        assert!(
            chart_end.contains("stroke-dashoffset=\"0\"") && !chart_end.contains("opacity=\"0\""),
            "chart-bar-increasing must redraw all bars back to visible: {chart_end}"
        );

        let receipt_end = svg_anim::sample_svg_at(&raw_by_name["receipt-text"], 0.9, None);
        assert!(
            receipt_end.contains("stroke-dashoffset=\"0\""),
            "receipt-text must redraw lines after staggered erase: {receipt_end}"
        );

        let scan_face_end = svg_anim::sample_svg_at(&raw_by_name["scan-face"], 0.8, None);
        assert!(
            !scan_face_end.contains("opacity=\"0\""),
            "scan-face must return to visible at end of cycle: {scan_face_end}"
        );

        let cloud_end = svg_anim::sample_svg_at(&raw_by_name["cloud-download"], 0.3, None);
        assert!(
            cloud_end.contains("translate(0 2)"),
            "cloud-download must translate downward to y=2: {cloud_end}"
        );

        let gh_spec = svg_anim::inspect_svg_animation(&raw_by_name["github"]).unwrap();
        assert!(gh_spec.loops(), "github tail wag must loop indefinitely");
        match gh_spec.mode {
            PlaybackMode::IntroLoop { intro_frames, .. } => {
                let gh_frames =
                    svg_anim::sample_svg_frames(&raw_by_name["github"], gh_spec.frame_count, None);
                assert!(
                    gh_frames[0].contains("stroke-dashoffset=\"1\""),
                    "github native frame 0 must play tail draw intro: {}",
                    gh_frames[0]
                );
                assert!(
                    gh_frames[intro_frames..].iter().all(|f| !f.contains("stroke-dashoffset=\"1\"")),
                    "github steady loop frames must not redraw tail"
                );
            }
            other => panic!("github must use IntroLoop playback mode, got {other:?}"),
        }

        let laugh_static = &static_by_name["laugh"];
        assert!(
            laugh_static.contains("M18 13a6 6 0 0 1-6 5 6 6 0 0 1-6-5h12Z"),
            "laugh static pose must preserve mouth path: {laugh_static}"
        );

        let connect_static = &static_by_name["connect"];
        assert!(
            connect_static.contains("l0.10 -0.10") || connect_static.contains("l2.5 -2.5"),
            "connect static pose must preserve prong paths: {connect_static}"
        );

        let wifi_mid = svg_anim::sample_svg_at(&raw_by_name["wifi-low"], 0.8, None);
        assert!(
            wifi_mid.contains("opacity=\"1\">?</text>"),
            "wifi-low must show '?' text with opacity=1 mid-animation: {wifi_mid}"
        );
        assert!(
            static_by_name["wifi-low"].contains("opacity=\"0\">?</text>"),
            "wifi-low static pose keeps '?' hidden at rest: {}",
            static_by_name["wifi-low"]
        );

        let vol_mid = svg_anim::sample_svg_at(&raw_by_name["volume"], 0.7, None);
        assert!(
            vol_mid.contains("d=\"M16 9a5 5 0 0 1 0 6\" opacity=\"1\""),
            "volume must reveal sound wave path with opacity=1 while hovered: {vol_mid}"
        );

        let sparkles_mid = svg_anim::sample_svg_at(&raw_by_name["sparkles"], 0.5, None);
        assert!(
            sparkles_mid.contains("d=\"M9.937") && sparkles_mid.contains("fill=\"currentColor\""),
            "sparkles must fill big star during hover: {sparkles_mid}"
        );
        let sparkles_late = svg_anim::sample_svg_at(&raw_by_name["sparkles"], 1.5, None);
        assert!(
            sparkles_late.contains("fill=\"currentColor\""),
            "sparkles big star must remain filled while small stars blink past 1s: {sparkles_late}"
        );
        let sparkles_static = &static_by_name["sparkles"];
        let big_star_tag = sparkles_static
            .split("<path ")
            .find(|seg| seg.contains("M9.937"))
            .and_then(|seg| seg.split('>').next())
            .expect("big star path in sparkles static pose");
        assert!(
            big_star_tag.contains("fill=\"none\"") && !big_star_tag.contains("fill=\"currentColor\""),
            "sparkles static pose big star <path> must stay outlined (fill=none), got: <path {big_star_tag}>"
        );

        let sun_early = svg_anim::sample_svg_at(&raw_by_name["sun"], 0.05, None);
        assert_eq!(
            sun_early.matches("opacity=\"0\"").count(),
            8,
            "sun rays must stay hidden before staggered begin delays: {sun_early}"
        );

        let lang_raw = &raw_by_name["languages"];
        assert!(
            lang_raw.contains("d=\"M7 2h1\" pathLength=\"1\"><animate attributeName=\"stroke-dasharray\" values=\"0 1;1 1\" dur=\"0.5s\" fill=\"freeze\""),
            "languages custom=0 path must not inherit parent svgControls stagger delay: {lang_raw}"
        );

        let rocket_spec = svg_anim::inspect_svg_animation(&raw_by_name["rocket"]).unwrap();
        assert!(
            (rocket_spec.duration_ms() - 12000.0).abs() < 1.0,
            "rocket reverse round-trip must preserve 12s period, got {}",
            rocket_spec.duration_ms()
        );
        let rocket_fwd = svg_anim::sample_svg_at(&raw_by_name["rocket"], 4.2, None);
        let rocket_rev = svg_anim::sample_svg_at(&raw_by_name["rocket"], 7.8, None);
        let rocket_tf = |s: &str| {
            s.split("translate(")
                .nth(1)
                .and_then(|rest| rest.split(')').next())
                .unwrap_or("")
                .to_owned()
        };
        assert_eq!(
            rocket_tf(&rocket_fwd),
            rocket_tf(&rocket_rev),
            "rocket reverse pass at 7.8s must mirror forward pass at 4.2s: fwd={} rev={}",
            rocket_tf(&rocket_fwd),
            rocket_tf(&rocket_rev)
        );

        let palette_early = svg_anim::sample_svg_at(&raw_by_name["palette"], 0.2, None);
        assert_eq!(
            palette_early.matches("scale(0 0)").count(),
            4,
            "palette dots must remain hidden at scale(0 0) while outline draws: {palette_early}"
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
            author_homepage("GitLab Inc.", "https://gitlab.com/gitlab-org/gitlab-services/design.gitlab.com").as_deref(),
            Some("https://gitlab.com/gitlab-org")
        );
        assert_eq!(
            author_homepage("Roy Heilbron (Struq)", "https://struq.nl/iconen").as_deref(),
            Some("https://struq.nl")
        );
        assert_eq!(
            author_homepage("ByteDance", "https://www.npmjs.com/package/@icon-park/svg/v/1.4.2"),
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
            assert!(seen.insert(lib), "duplicate library in browse_order: {}", lib.key());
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
        let tsx = snippet(item, opts, true, SnippetKind::Tsx);
        let rust = snippet(item, opts, true, SnippetKind::Rust);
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
        let lucide_tsx = snippet(lucide_item, lucide_opts, true, SnippetKind::Tsx);
        let lucide_rust = snippet(lucide_item, lucide_opts, true, SnippetKind::Rust);
        assert!(lucide_tsx.contains("size={37.25}"), "lucide tsx: {lucide_tsx}");
        assert!(lucide_tsx.contains("strokeWidth={1.73}"), "lucide tsx: {lucide_tsx}");
        assert!(
            lucide_rust.contains("use nsh_icons_core::{icon_with_stroke, Rgb};"),
            "lucide rust: {lucide_rust}"
        );
        assert!(
            lucide_rust.contains("icon_with_stroke(glyph, Some(Rgb::new(37, 99, 235)), 1.73).size(px(37.25))"),
            "lucide rust: {lucide_rust}"
        );
    }
}
