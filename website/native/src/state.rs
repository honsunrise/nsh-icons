//! The workbench's library, search, category, selection, lazy pack store,
//! and preview options, plus derived results and snippets consumed by the UI.

use std::{collections::HashMap, sync::LazyLock, time::Duration};

use nsh_base::{ToastManager, ToastMotion, ToastOptions, ToastStackState, ToastTransitionStatus};
use nsh_core::{
    prelude::*,
    time::{Instant, now},
};

use crate::{
    model::{
        self, InkColor, Item, KubaiLineVariant, KubaiVariant, Library, MotionFilter, Options,
        SetFilter, SnippetKind,
    },
    store::StoreSignals,
};
use nsh_icons_core::animation::{PlaybackOptions, RepeatMode};
use nsh_icons_kubai::line::LineShape as KubaiLineShape;

/// Which in-app license reader view is open, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LicenseSheetMode {
    Closed,
    Library(Library),
    PolicyOverview,
}

const WIDE: f32 = 1000.0;
const DOCKED_INSPECTOR: f32 = 760.0;
const WIDE_INSPECTOR: f32 = 1280.0;

pub fn wide() -> bool {
    window().width.0 >= WIDE
}

pub fn docked_inspector() -> bool {
    window().width.0 >= DOCKED_INSPECTOR
}

pub fn docked_inspector_width() -> f32 {
    if window().width.0 >= WIDE_INSPECTOR {
        384.0
    } else {
        360.0
    }
}

pub fn step_index(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 || delta == 0 {
        return None;
    }
    match current {
        Some(idx) if idx < len => {
            let next = idx as isize + delta;
            if next < 0 || next >= len as isize {
                None
            } else {
                Some(next as usize)
            }
        }
        _ => Some(if delta > 0 { 0 } else { len - 1 }),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ClearScope {
    Search,
    Category,
    All,
}

#[derive(Clone, PartialEq)]
pub struct ClearedFilters {
    pub query: String,
    pub category: Option<String>,
    pub scroll: Point<Points>,
    pub revision: u64,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallCopy {
    pub command: String,
    pub outcome: crate::clipboard::Outcome,
}

pub fn install_copy_outcome(
    copy: Option<&InstallCopy>,
    command: &str,
) -> Option<crate::clipboard::Outcome> {
    copy.filter(|copy| copy.command.as_str() == command)
        .map(|copy| copy.outcome)
}

fn push_filter_toast(
    manager: &mut ToastManager<u64, ClearedFilters>,
    id: u64,
    data: ClearedFilters,
    at: Instant,
) {
    manager.dismiss_all(at);
    manager.push(
        id,
        data,
        ToastOptions::timeout(Some(Duration::from_secs(5))),
        at,
    );
}

#[derive(Clone, Copy)]
pub struct ToastState {
    manager: Stored<ToastManager<u64, ClearedFilters>>,
    pub shown: Signal<Vec<(u64, ClearedFilters, ToastTransitionStatus)>>,
    stack: ToastStackState,
    next_id: Stored<u64>,
}

impl ToastState {
    fn new() -> Self {
        let manager = stored(ToastManager::<u64, ClearedFilters>::new(ToastMotion {
            duration: Duration::from_millis(180),
            exit_duration: Duration::from_millis(140),
            collapsed_peek: Points(0.0),
            expanded_gap: Points(0.0),
            collapsed_scale_step: 0.0,
            collapsed_visible: 1,
        }));
        let shown = signal(Vec::new());
        let stack = ToastStackState::new();
        let sync = move || {
            shown.set(manager.with(|m| {
                m.visible(1)
                    .map(|(id, value, status)| (*id, value.clone(), status))
                    .collect()
            }));
        };
        set_interval(Duration::from_millis(50), move || {
            if manager.with(|m| m.advance(now(), stack.is_expanded()).changed) {
                sync();
            }
        });
        Self {
            manager,
            shown,
            stack,
            next_id: stored(1),
        }
    }

    fn sync(self) {
        self.shown.set(self.manager.with(|m| {
            m.visible(1)
                .map(|(id, value, status)| (*id, value.clone(), status))
                .collect()
        }));
    }

    fn push(self, data: ClearedFilters) {
        let id = self.next_id.with(|next| {
            let id = *next;
            *next += 1;
            id
        });
        self.manager.with(|m| push_filter_toast(m, id, data, now()));
        self.sync();
    }

    pub fn dismiss(self, id: u64) {
        self.manager.with(|m| m.dismiss(&id, now()));
        self.sync();
    }

    fn dismiss_all(self) {
        if self
            .manager
            .with(|m| !m.is_empty() && !m.dismiss_all(now()).is_empty())
        {
            self.sync();
        }
    }

    pub fn stack_state(self) -> ToastStackState {
        self.stack
    }
}

/// Match summary for one icon set under the active global search query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetMatch {
    pub library: Library,
    /// `None` while `global-search.pack` is still downloading for an unindexed set.
    pub icon_matches: Option<usize>,
    pub name_matched: bool,
}

static SET_SEARCH_TEXTS: LazyLock<Vec<(Library, String)>> = LazyLock::new(|| {
    Library::all()
        .map(|library| {
            let searchable = crate::search::normalize(&format!(
                "{} {} {}",
                library.name(),
                library.key(),
                library.crate_name()
            ));
            (library, searchable)
        })
        .collect()
});

#[derive(Clone, Copy)]
pub struct SiteState {
    /// Lazy binary pack store revision signals.
    pub store: StoreSignals,
    /// The selected library.
    pub library: Signal<Library>,
    /// A collection whose `index.pack` is currently downloading.
    pub loading: Signal<Option<Library>>,
    /// Global search input text (icons and icon sets).
    pub query: Signal<String>,
    /// Selected category id.
    pub category: Signal<Option<String>>,
    /// Per-collection selected icon.
    selected: Signal<HashMap<Library, Item>>,
    /// Whether the specimen inspector sheet is open.
    pub inspect: Signal<bool>,
    /// Active sidebar license filter (`All` or a `LicenseTier`).
    pub set_filter: Signal<SetFilter>,
    /// Icon-level animation filter (`All`, `Animated`, or `Static`).
    pub motion_filter: Signal<MotionFilter>,
    /// Active in-app license reader sheet state.
    pub license_sheet: Signal<LicenseSheetMode>,
    /// Selected appearance mode (`Light`, `System`, or `Dark`); defaults to `System`.
    pub appearance: Signal<Appearance>,
    pub detail_revealed: Stored<bool>,
    pub size: Signal<f32>,
    pub ink_color: Signal<Option<InkColor>>,
    pub stroke_width: Signal<f32>,
    pub snippet_kind: Signal<SnippetKind>,
    pub variant: Signal<KubaiVariant>,
    pub line_variant: Signal<KubaiLineVariant>,
    pub line_shape: Signal<KubaiLineShape>,
    pub grid_line_shape: Signal<KubaiLineShape>,
    pub line_shape_apart: Signal<bool>,
    app_owner: Owner,
    grid_shape_seq: Stored<u64>,
    grid_shape_last: Stored<Option<nsh_core::time::Instant>>,
    grid_shape_task: Stored<Option<Spawned<()>>>,
    pub motion: Signal<bool>,
    pub repeat_mode: Signal<RepeatMode>,
    pub speed: Signal<f32>,
    pub start_frame: Signal<f32>,
    pub end_frame: Signal<f32>,
    pub playing: Signal<bool>,
    pub current_frame: Signal<usize>,
    pub play_seq: Signal<u64>,
    pub scrub_seq: Signal<u64>,
    play_counter: Stored<u64>,
    pub filtered: Memo<Vec<Item>>,
    /// Matching icon sets and hit counts for the active global query.
    pub search_set_matches: Memo<Vec<SetMatch>>,
    /// Whether `global-search.pack` is still downloading for the active query.
    pub global_search_loading: Memo<bool>,
    /// Whether downloading or decoding `global-search.pack` failed.
    pub global_search_failed: Memo<bool>,
    pub supports_color: Memo<bool>,
    pub install_snippet: Memo<String>,
    pub snippet: Memo<String>,
    pub copy_result: Signal<Option<(String, crate::clipboard::Outcome)>>,
    pub install_copy: Signal<Option<InstallCopy>>,
    install_copy_seq: Stored<u64>,
    pub filter_revision: Signal<u64>,
    pub catalog_scroll: Stored<Point<Points>>,
    pub pending_scroll: Signal<Option<Point<Points>>>,
    pub toast: ToastState,
}

impl SiteState {
    pub fn new() -> Self {
        let store = StoreSignals::new();
        let initial = Library::default_library();
        let initial_ready = store.get_or_fetch_index(initial.0).is_some();
        let mut initial_selected = HashMap::<Library, Item>::new();
        if initial_ready {
            if let Some(opening) = initial.opening_icon() {
                initial_selected.insert(initial, opening);
            }
        }
        let library = signal(initial);
        let loading = signal((!initial_ready).then_some(initial));
        let query = signal(String::new());
        let category = signal(None::<String>);
        let selected = signal(initial_selected);
        let inspect = signal(false);
        let detail_revealed = stored(false);
        let options = Options::default();
        let size = signal(options.size);
        let ink_color = signal(options.color);
        let stroke_width = signal(options.stroke_width);
        let snippet_kind = signal(SnippetKind::default());
        let variant = signal(options.variant);
        let line_variant = signal(options.line_variant);
        let line_shape = signal(options.line_shape);
        let grid_line_shape = signal(options.line_shape);
        let line_shape_apart = signal(false);
        let app_owner = Owner::current();
        let grid_shape_seq = stored(0_u64);
        let grid_shape_last = stored(None::<nsh_core::time::Instant>);
        let grid_shape_task = stored(None::<Spawned<()>>);
        let motion = signal(options.motion);
        let repeat_mode = signal(options.playback.repeat);
        let speed = signal(options.playback.speed);
        let start_frame = signal(options.playback.start_frame);
        let end_frame = signal(options.playback.end_frame);
        let playing = signal(false);
        let current_frame = signal(0_usize);
        let play_seq = signal(0_u64);
        let scrub_seq = signal(0_u64);
        let play_counter = stored(0_u64);

        // Clear the loading overlay and populate opening selection as soon as `index.pack` arrives.
        effect(move || {
            let _rev = store.index_rev.get();
            let current_lib = library.get();
            if current_lib.indexed() {
                if loading.get_untracked() == Some(current_lib) {
                    loading.set(None);
                }
                if selected.with_untracked(|m| !m.contains_key(&current_lib)) {
                    if let Some(opening) = current_lib.opening_icon() {
                        selected.update(|m| {
                            m.insert(current_lib, opening);
                        });
                    }
                }
            }
        });

        let set_filter = signal(SetFilter::All);
        let motion_filter = signal(MotionFilter::All);

        let filtered = computed(move || {
            let _rev = store.index_rev.get();
            let lib = library.get();
            let q = query.get();
            let cat = category.get();
            let mf = motion_filter.get();
            model::filter(lib, &q, cat.as_deref(), mf)
        });

        let global_search_failed = computed(move || {
            let _grev = store.global_search_rev.get();
            let q = query.get();
            if q.trim().is_empty() {
                return false;
            }
            crate::store::global_search_failed()
        });

        let global_search_loading = computed(move || {
            let _grev = store.global_search_rev.get();
            let q = query.get();
            let raw = q.trim();
            if raw.is_empty()
                || crate::search::normalize(raw).is_empty()
                || crate::store::global_search_failed()
            {
                return false;
            }
            store.get_or_fetch_global_search().is_none()
        });

        let search_set_matches = computed(move || {
            let _grev = store.global_search_rev.get();
            let _irev = store.index_rev.get();
            let q = query.get();
            let trimmed = q.trim();
            if trimmed.is_empty() {
                return Vec::new();
            }
            let norm_query = crate::search::normalize(trimmed);
            if norm_query.is_empty() {
                return Vec::new();
            }
            let filter_mode = set_filter.get();
            let mf = motion_filter.get();
            let expanded = crate::search::ExpandedQuery::parse(trimmed);
            let global_counts = store
                .get_or_fetch_global_search()
                .map(|idx| idx.count_matches(&expanded, mf));

            let mut results = Vec::new();
            for &(lib, ref searchable_name) in SET_SEARCH_TEXTS.iter() {
                if !filter_mode.matches(lib) || !mf.matches_library(lib) {
                    continue;
                }
                let name_matched = !norm_query.is_empty()
                    && norm_query
                        .split_whitespace()
                        .all(|word| searchable_name.contains(word));
                let icon_matches = if lib.indexed() {
                    Some(model::filter(lib, trimmed, None, mf).len())
                } else {
                    global_counts
                        .as_ref()
                        .and_then(|counts| counts.get(lib.0 as usize).copied())
                };
                if icon_matches.is_some_and(|n| n > 0) || name_matched {
                    results.push(SetMatch {
                        library: lib,
                        icon_matches,
                        name_matched,
                    });
                }
            }
            results.sort_by(|a, b| {
                b.name_matched
                    .cmp(&a.name_matched)
                    .then_with(|| {
                        b.icon_matches
                            .unwrap_or(0)
                            .cmp(&a.icon_matches.unwrap_or(0))
                    })
                    .then_with(|| a.library.name().cmp(b.library.name()))
            });
            results
        });

        let supports_color = computed(move || {
            let _idx = store.index_rev.get();
            let _chk = store.chunk_rev.get();
            selected
                .with(|items| items.get(&library.get()).copied())
                .is_some_and(|item| model::can_color(item, store))
        });

        let install_snippet = computed(move || {
            let _idx = store.index_rev.get();
            let chosen = selected.with(|items| items.get(&library.get()).copied());
            chosen
                .filter(|item| item.library() == library.get())
                .map(model::install_snippet)
                .unwrap_or_default()
        });

        let snippet = computed(move || {
            let _idx = store.index_rev.get();
            let _chk = store.chunk_rev.get();
            let chosen = selected.with(|items| items.get(&library.get()).copied());
            chosen
                .filter(|item| item.library() == library.get())
                .map(|item| {
                    model::snippet(
                        item,
                        Options {
                            size: size.get(),
                            color: ink_color.get(),
                            stroke_width: stroke_width.get(),
                            variant: variant.get(),
                            line_variant: line_variant.get(),
                            line_shape: line_shape.get(),
                            motion: motion.get(),
                            playback: PlaybackOptions {
                                repeat: repeat_mode.get(),
                                speed: speed.get(),
                                start_frame: start_frame.get(),
                                end_frame: end_frame.get(),
                            },
                        },
                        supports_color.get(),
                        model::needs_raster(item, store),
                        snippet_kind.get(),
                    )
                })
                .unwrap_or_default()
        });

        Self {
            store,
            library,
            loading,
            query,
            category,
            selected,
            inspect,
            set_filter,
            motion_filter,
            license_sheet: signal(LicenseSheetMode::Closed),
            appearance: signal(Appearance::System),
            detail_revealed,
            size,
            ink_color,
            stroke_width,
            snippet_kind,
            variant,
            line_variant,
            line_shape,
            grid_line_shape,
            line_shape_apart,
            app_owner,
            grid_shape_seq,
            grid_shape_last,
            grid_shape_task,
            motion,
            repeat_mode,
            speed,
            start_frame,
            end_frame,
            playing,
            current_frame,
            play_seq,
            scrub_seq,
            play_counter,
            filtered,
            search_set_matches,
            global_search_loading,
            global_search_failed,
            supports_color,
            install_snippet,
            snippet,
            copy_result: signal(None),
            install_copy: signal(None),
            install_copy_seq: stored(0),
            filter_revision: signal(0),
            catalog_scroll: stored(Point::default()),
            pending_scroll: signal(None),
            toast: ToastState::new(),
        }
    }

    pub fn set_appearance(self, next: Appearance) {
        self.appearance.set(next);
        crate::theme::set_appearance(next);
    }

    pub fn playback_options(self) -> PlaybackOptions {
        PlaybackOptions {
            repeat: self.repeat_mode.get(),
            speed: self.speed.get(),
            start_frame: self.start_frame.get(),
            end_frame: self.end_frame.get(),
        }
    }

    pub fn current(self) -> Option<Item> {
        let library = self.library.get();
        let chosen = self.selected.with(|items| items.get(&library).copied());
        chosen.filter(|item| item.library() == library)
    }

    pub fn current_position(self) -> Option<(usize, usize)> {
        let current = self.current()?;
        self.filtered.with(|items| {
            let index = items.iter().position(|item| *item == current)?;
            Some((index, items.len()))
        })
    }

    pub fn step_selection(self, delta: isize) {
        let current = self.current();
        let target = self.filtered.with_untracked(|items| {
            let current_idx = current.and_then(|c| items.iter().position(|item| *item == c));
            let next_idx = step_index(current_idx, items.len(), delta)?;
            items.get(next_idx).copied()
        });
        if let Some(item) = target {
            self.select(item);
        }
    }

    pub fn select(self, item: Item) {
        // Ensure the item's payload (and Kubai motion chunk, if applicable) is resident.
        if let Some(cid) = item.chunk_id() {
            crate::store::clear_failed_chunk(item.library.0, false, cid);
            let _ = self.store.get_or_fetch_chunk(item.library.0, cid);
        }
        if let Some(mcid) = item.kubai_motion_chunk_id() {
            crate::store::clear_failed_chunk(item.library.0, true, mcid);
            let _ = self.store.get_or_fetch_motion_chunk(item.library.0, mcid);
        }
        let should_play = !reduce_motion() && self.motion.get_untracked() && item.supports_motion();
        let next_seq = if should_play { self.next_play_seq() } else { 0 };
        let initial_frame = if let Some(spec) = item.animation_spec(self.store) {
            let (lo, _) = self
                .playback_options_untracked()
                .frame_bounds(spec.frame_count);
            lo
        } else {
            0
        };
        batch(|| {
            self.copy_result.set(None);
            self.selected.update(|items| {
                items.insert(item.library(), item);
            });
            self.current_frame.set(initial_frame);
            self.playing.set(should_play);
            self.play_seq.set(next_seq);
            self.inspect.set(true);
        });
    }

    fn playback_options_untracked(self) -> PlaybackOptions {
        PlaybackOptions {
            repeat: self.repeat_mode.get_untracked(),
            speed: self.speed.get_untracked(),
            start_frame: self.start_frame.get_untracked(),
            end_frame: self.end_frame.get_untracked(),
        }
    }

    pub fn browse(self) {
        self.detail_revealed.replace(false);
        self.playing.set(false);
        self.play_seq.set(0);
        self.inspect.set(false);
    }

    pub fn open_license(self, library: Library) {
        let key = library.license_key();
        if crate::store::license_failed(key) {
            self.store.retry_license(key);
        } else {
            let _ = self.store.get_or_fetch_license(key);
        }
        self.license_sheet.set(LicenseSheetMode::Library(library));
    }

    pub fn open_license_policy(self) {
        self.license_sheet.set(LicenseSheetMode::PolicyOverview);
    }

    pub fn close_license(self) {
        self.license_sheet.set(LicenseSheetMode::Closed);
    }

    pub fn set_filter_mode(self, filter: SetFilter) {
        self.set_filter.set(filter);
    }

    pub fn set_motion_filter(self, next: MotionFilter) {
        if self.motion_filter.get_untracked() == next {
            return;
        }
        self.motion_filter.set(next);
        let current = self.library.get_untracked();
        if !next.matches_library(current) {
            let license_filter = self.set_filter.get_untracked();
            if let Some(replacement) = Library::browse_order()
                .iter()
                .copied()
                .find(|&lib| license_filter.matches(lib) && next.matches_library(lib))
                .or_else(|| {
                    Library::browse_order()
                        .iter()
                        .copied()
                        .find(|&lib| next.matches_library(lib))
                })
            {
                self.set_library(replacement);
            }
        }
    }

    /// Switches library while keeping the active icon search query intact, unless
    /// the index confirmed zero icon hits inside a set matched only by its name.
    pub fn set_library_from_search(
        self,
        next: Library,
        icon_matches: Option<usize>,
        name_matched: bool,
    ) {
        let should_clear_query = !self.query.with_untracked(|q| q.trim().is_empty())
            && icon_matches == Some(0)
            && name_matched;
        if should_clear_query {
            self.query.set(String::new());
        }
        self.set_library(next);
    }

    pub fn retry_global_search(self) {
        self.store.retry_global_search();
    }

    /// Switches library and triggers lazy fetch of its `index.pack` when not yet cached.
    pub fn set_library(self, next: Library) {
        self.browse();
        if self.library.get_untracked() == next && next.indexed() {
            self.store.retry_failed_chunks(next.0);
            self.loading.set(None);
            return;
        }
        self.store.retry_failed_chunks(next.0);
        self.invalidate_install_copy();
        let ready = if crate::store::index_failed(next.0) {
            self.store.retry_index(next.0);
            false
        } else {
            self.store.get_or_fetch_index(next.0).is_some()
        };
        batch(|| {
            self.library.set(next);
            self.loading.set(if ready { None } else { Some(next) });
            self.filters_changed();
            if ready {
                self.selected.update(|items| {
                    if let std::collections::hash_map::Entry::Vacant(entry) = items.entry(next) {
                        if let Some(item) = next.opening_icon() {
                            entry.insert(item);
                        }
                    }
                });
            }
            self.category.set(None);
        });
        if !ready {
            announce_for_accessibility(crate::i18n::tr_args(
                "grid.loading_a11y",
                &[("name", &next.name())],
            ));
        }
    }

    fn filters_changed(self) {
        self.filter_revision.update(|revision| *revision += 1);
        self.toast.dismiss_all();
    }

    fn invalidate_install_copy(self) {
        self.install_copy_seq.with(|sequence| *sequence += 1);
        self.install_copy.set(None);
    }

    pub fn set_query(self, text: String) {
        if !docked_inspector() {
            self.browse();
        }
        batch(|| {
            self.query.set(text);
            self.filters_changed();
        });
    }

    pub fn set_category(self, category: Option<String>) {
        if !docked_inspector() {
            self.browse();
        }
        batch(|| {
            self.category.set(category);
            self.filters_changed();
        });
    }

    pub fn clear_filters_with_undo(self, scope: ClearScope) {
        let query = self.query.get_untracked();
        let category = self.category.get_untracked();
        match scope {
            ClearScope::Search if query.is_empty() => return,
            ClearScope::Category if category.is_none() => return,
            ClearScope::All if query.is_empty() && category.is_none() => return,
            _ => {}
        }
        let scroll = self.catalog_scroll.with(|s| *s);
        match scope {
            ClearScope::Search => self.set_query(String::new()),
            ClearScope::Category => self.set_category(None),
            ClearScope::All => {
                self.set_query(String::new());
                self.set_category(None);
            }
        }
        let revision = self.filter_revision.get_untracked();
        let message = match scope {
            ClearScope::Search => "toast.search_cleared",
            ClearScope::Category => "toast.category_cleared",
            ClearScope::All => "toast.filters_cleared",
        };
        self.toast.push(ClearedFilters {
            query,
            category,
            scroll,
            revision,
            message,
        });
    }

    pub fn undo_filters(self, id: u64, data: &ClearedFilters) {
        if self.filter_revision.get_untracked() != data.revision {
            self.toast.dismiss(id);
            return;
        }
        self.toast.dismiss(id);
        self.set_query(data.query.clone());
        self.set_category(data.category.clone());
        self.pending_scroll.set(Some(data.scroll));
    }

    pub fn set_size(self, size: f32) {
        self.size.set(crate::model::normalize_size(size));
    }

    pub fn set_ink_color(self, color: Option<InkColor>) {
        self.ink_color.set(color);
    }

    pub fn set_stroke_width(self, width: f32) {
        self.stroke_width
            .set(crate::model::normalize_stroke_width(width));
    }

    pub fn set_snippet_kind(self, kind: SnippetKind) {
        self.snippet_kind.set(kind);
    }

    pub fn copy_install(self, command: String) {
        let sequence = self.install_copy_seq.with(|sequence| {
            *sequence += 1;
            *sequence
        });
        crate::clipboard::copy(command.clone(), move |outcome| {
            if self.install_copy_seq.with(|current| *current) != sequence {
                return;
            }
            self.install_copy
                .set(Some(InstallCopy { command, outcome }));
            set_timeout(Duration::from_millis(1800), move || {
                if self.install_copy_seq.with(|current| *current) == sequence {
                    self.install_copy.set(None);
                }
            });
        });
    }

    pub fn set_variant(self, variant: KubaiVariant) {
        self.variant.set(variant);
    }

    pub fn set_line_variant(self, variant: KubaiLineVariant) {
        self.line_variant.set(variant);
    }

    pub fn set_line_shape_immediate(self, shape: KubaiLineShape) {
        let shape = shape.normalized();
        self.grid_shape_seq.with(|s| *s = s.wrapping_add(1));
        if let Some(prev) = self.grid_shape_task.replace(None) {
            prev.cancel();
        }
        self.grid_shape_last.replace(Some(nsh_core::time::now()));
        batch(|| {
            self.line_shape.set(shape);
            self.grid_line_shape.set(shape);
        });
    }

    pub fn set_line_shape(self, shape: KubaiLineShape) {
        const GRID_INSPECT_SETTLE_MS: u64 = 110;
        const GRID_MASTHEAD_THROTTLE_MS: u64 = 90;
        let shape = shape.normalized();
        self.line_shape.set(shape);
        let seq = self.grid_shape_seq.with(|s| {
            *s = s.wrapping_add(1);
            *s
        });
        if let Some(prev) = self.grid_shape_task.replace(None) {
            prev.cancel();
        }
        // When the specimen inspector is open, it updates live at 60fps on 1 SVG; settle-debounce
        // the background ~100-tile grid so continuous slider dragging never stalls on bulk rasterization.
        // When the inspector is closed (masthead slider), use a 90ms leading+trailing cadence paired
        // with the grid's VSync tile budget so visible icons preview smoothly during drag.
        let delay = if self.inspect.get_untracked() {
            Duration::from_millis(GRID_INSPECT_SETTLE_MS)
        } else {
            let now = nsh_core::time::now();
            let throttle = Duration::from_millis(GRID_MASTHEAD_THROTTLE_MS);
            let elapsed = self
                .grid_shape_last
                .with(|prev| prev.map(|t| now.saturating_duration_since(t)));
            if elapsed.is_none_or(|d| d >= throttle) {
                self.grid_shape_last.replace(Some(now));
                if self.grid_line_shape.get_untracked() != shape {
                    self.grid_line_shape.set(shape);
                }
                return;
            }
            throttle
                .saturating_sub(elapsed.unwrap_or(Duration::ZERO))
                .max(Duration::from_millis(16))
        };
        let owner = self.app_owner;
        let handle = owner.run(|| {
            set_timeout(delay, move || {
                let _ = self.grid_shape_task.replace(None);
                if self.grid_shape_seq.with(|s| *s) == seq
                    && self.grid_line_shape.get_untracked() != shape
                {
                    self.grid_shape_last.replace(Some(nsh_core::time::now()));
                    self.grid_line_shape.set(shape);
                }
            })
        });
        self.grid_shape_task.replace(Some(handle));
    }

    pub fn set_motion(self, on: bool) {
        if on {
            if let Some(item) = self.current() {
                if let Some(mcid) = item.kubai_motion_chunk_id() {
                    let _ = self.store.get_or_fetch_motion_chunk(item.library.0, mcid);
                }
            }
            let auto_play = !reduce_motion();
            let next = if auto_play { self.next_play_seq() } else { 0 };
            batch(|| {
                self.motion.set(true);
                self.playing.set(auto_play);
                self.play_seq.set(next);
            });
        } else {
            batch(|| {
                self.motion.set(false);
                self.playing.set(false);
                self.play_seq.set(0);
            });
        }
    }

    pub fn set_repeat_mode(self, mode: RepeatMode) {
        let next = self.next_play_seq();
        batch(|| {
            self.repeat_mode.set(mode);
            if self.inspect.get_untracked() && self.motion.get_untracked() {
                self.playing.set(true);
                self.play_seq.set(next);
            }
        });
    }

    pub fn set_speed(self, speed: f32) {
        self.speed.set(speed.clamp(0.1, 4.0));
    }

    pub fn set_frame_range(self, start: f32, end: f32, preview_frame: Option<usize>) {
        let s = start.clamp(0.0, 1.0);
        let e = end.clamp(s, 1.0);
        batch(|| {
            self.start_frame.set(s);
            self.end_frame.set(e);
            if let Some(frame) = preview_frame {
                self.playing.set(false);
                self.current_frame.set(frame);
                self.scrub_seq.update(|v| *v = v.wrapping_add(1));
            }
        });
    }

    pub fn scrub_to_frame(self, frame: usize) {
        batch(|| {
            self.playing.set(false);
            self.current_frame.set(frame);
            self.scrub_seq.update(|v| *v = v.wrapping_add(1));
        });
    }

    pub fn play(self) {
        if !self.inspect.get_untracked() || !self.motion.get_untracked() {
            return;
        }
        let next = self.next_play_seq();
        batch(|| {
            self.playing.set(true);
            self.play_seq.set(next);
        });
    }

    pub fn toggle_playback(self) {
        if !self.inspect.get_untracked() || !self.motion.get_untracked() {
            return;
        }
        if self.playing.get_untracked() {
            self.playing.set(false);
        } else {
            self.play();
        }
    }

    pub fn copy_install_snippet(self) {
        let cmd = self.install_snippet.get_untracked();
        if !cmd.is_empty() {
            self.copy_install(cmd);
        }
    }

    fn next_play_seq(self) -> u64 {
        self.play_counter.with(|counter| {
            *counter = counter.wrapping_add(1).max(1);
            *counter
        })
    }

    pub fn copy_snippet(self) {
        if self.current().is_some() {
            let text = self.snippet.get_untracked();
            let requested = text.clone();
            crate::clipboard::copy(text, move |outcome| {
                self.copy_result.set(Some((requested, outcome)));
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::Outcome;
    use nsh_base::{ToastManager, ToastMotion};
    use nsh_core::{Point, Points, time::now};
    use std::time::Duration;

    fn cleared(message: &'static str) -> ClearedFilters {
        ClearedFilters {
            query: String::new(),
            category: None,
            scroll: Point::default(),
            revision: 0,
            message,
        }
    }

    #[test]
    fn install_copy_feedback_is_bound_to_the_displayed_command() {
        let requested = InstallCopy {
            command: "nsh add nsh-icons-lucide".into(),
            outcome: Outcome::Requested,
        };
        assert_eq!(
            install_copy_outcome(Some(&requested), "nsh add nsh-icons-lucide"),
            Some(Outcome::Requested)
        );
        assert_eq!(
            install_copy_outcome(Some(&requested), "nsh add nsh-icons-kubai"),
            None
        );
        let copied = InstallCopy {
            outcome: Outcome::Copied,
            ..requested
        };
        assert_eq!(
            install_copy_outcome(Some(&copied), "nsh add nsh-icons-lucide"),
            Some(Outcome::Copied)
        );
        assert_eq!(install_copy_outcome(None, "nsh add nsh-icons-lucide"), None);
    }

    #[test]
    fn a_new_filter_clear_cannot_reveal_an_older_undo() {
        let mut manager = ToastManager::<u64, ClearedFilters>::new(ToastMotion {
            duration: Duration::from_millis(180),
            exit_duration: Duration::from_millis(140),
            collapsed_peek: Points(0.0),
            expanded_gap: Points(0.0),
            collapsed_scale_step: 0.0,
            collapsed_visible: 1,
        });
        let start = now();
        push_filter_toast(&mut manager, 1, cleared("Search cleared"), start);
        let _ = manager.advance(start + Duration::from_millis(200), false);
        push_filter_toast(
            &mut manager,
            2,
            cleared("Category cleared"),
            start + Duration::from_millis(300),
        );
        let _ = manager.advance(start + Duration::from_millis(600), false);
        assert_eq!(
            manager.visible(1).map(|(id, _, _)| *id).collect::<Vec<_>>(),
            vec![2]
        );
        assert!(manager.dismiss(&2, start + Duration::from_millis(700)));
        let _ = manager.advance(start + Duration::from_millis(900), false);
        assert!(manager.visible(1).next().is_none());
    }

    #[test]
    fn step_index_navigates_within_bounds_and_handles_missing_selection() {
        assert_eq!(step_index(Some(0), 5, -1), None);
        assert_eq!(step_index(Some(0), 5, 1), Some(1));
        assert_eq!(step_index(Some(4), 5, 1), None);
        assert_eq!(step_index(Some(4), 5, -1), Some(3));
        assert_eq!(step_index(None, 5, 1), Some(0));
        assert_eq!(step_index(None, 5, -1), Some(4));
        assert_eq!(step_index(Some(0), 0, 1), None);
        assert_eq!(step_index(Some(2), 5, 0), None);
    }
}
