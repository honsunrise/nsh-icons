//! Lazy-loading v2 solid-Zstd binary pack store with bounded HTTP priority
//! scheduling, dual-tier chunk caching, lazy search haystacks, and dedicated
//! semantic micro-bundles.
//!
//! Only `manifest.bin` (~14 KB Zstd) is embedded in the application binary.
//! Every collection's columnar front-coded index (`index.pack`), solid Zstd
//! payload chunks (`chunk-NNN.bin`), Kubai motion chunks (`motion-NNN.bin`),
//! semantic micro-bundles (`semantic/*.pack`), and verbatim license documents
//! (`licenses/<key>.bin`) are fetched on demand via NSH's `asset:/` transport.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    sync::{Arc, LazyLock, Mutex, OnceLock},
};

use nsh_core::prelude::*;
use serde::Deserialize;

const MANIFEST_BYTES: &[u8] = include_bytes!("manifest.bin");
const ASSET_PREFIX: &str = "asset:/@nsh-icons-site/packs";
/// Hard memory ceiling for cached compressed Zstd chunks inside WASM linear memory.
const MAX_COMPRESSED_CHUNK_CACHE_BYTES: usize = 48 * 1024 * 1024;
/// Maximum number of hot decompressed chunks kept ready for zero-copy icon reads.
const MAX_HOT_DECODED_CHUNKS: usize = 16;
/// Maximum number of concurrent HTTP fetches to match browser connection pools cleanly.
const MAX_CONCURRENT_FETCHES: usize = 6;
/// Bounded automatic retry delays (ms) when a chunk fetch fails before surfacing an error state.
const CHUNK_RETRY_BACKOFFS_MS: &[u64] = &[600, 1800];
/// Bounded automatic retry delays (ms) when an index/semantic fetch fails before surfacing an error.
const INDEX_RETRY_BACKOFFS_MS: &[u64] = &[400, 1200, 2500];

const FEATURED_SPECIMENS: &[&str] = &[
    "folder",
    "search",
    "house",
    "heart",
    "settings",
    "calendar",
    "cloud",
    "mail",
    "lock",
    "arrow-right",
    "check",
    "image",
];

/// Rendering engine family for a collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum CollectionKind {
    #[serde(rename = "kubai-layered")]
    KubaiLayered,
    #[serde(rename = "kubai-duotone")]
    KubaiDuotone,
    #[serde(rename = "kubai-line")]
    KubaiLine,
    #[serde(rename = "publisher")]
    Publisher,
}

/// Static manifest header for one icon collection.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionEntry {
    pub key: String,
    pub kind: CollectionKind,
    pub name: String,
    pub crate_name: String,
    pub count: usize,
    pub animated_count: usize,
    pub opening_icon: String,
    pub license: String,
    pub license_key: String,
    pub license_url: String,
    pub author: String,
    pub source: String,
    pub version: String,
    pub palette: bool,
    pub category: String,
    #[serde(default)]
    pub chunk_count: usize,
}

#[derive(Deserialize)]
struct ManifestFile {
    collections: Vec<CollectionEntry>,
}

/// Global manifest decoded once from `manifest.bin` (Zstd).
pub static MANIFEST: LazyLock<Vec<CollectionEntry>> = LazyLock::new(|| {
    let raw = decompress_zstd(MANIFEST_BYTES).expect("embedded manifest.bin is valid zstd");
    let parsed: ManifestFile =
        serde_json::from_slice(&raw).expect("embedded manifest.bin is valid JSON");
    parsed.collections
});

/// Decoded license obligations and verbatim upstream text for one icon set.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LicenseDocument {
    pub obligations: Vec<String>,
    pub text: String,
}

/// One icon record inside a collection's `index.pack`.
#[derive(Clone, Copy, Debug)]
pub struct PackRecord {
    pub name_off: u32,
    pub name_len: u16,
    pub cat_set_id: u16,
    pub flags: u16,
    pub chunk_id: u16,
    pub raw_off: u32,
    pub raw_len: u32,
    #[allow(dead_code)]
    pub static_off: u32,
    #[allow(dead_code)]
    pub static_len: u32,
}

impl PackRecord {
    pub const fn is_animated(self) -> bool {
        (self.flags & 1) != 0
    }

    pub const fn loops(self) -> bool {
        (self.flags & 2) != 0
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ExtraMeta {
    pub tags_off: u32,
    pub tags_len: u16,
    pub tone_off: u32,
    pub tone_len: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct MotionRef {
    pub chunk_id: u16,
    pub off: u32,
    pub len: u32,
}

/// Parsed per-collection search and chunk index (`packs/<key>/index.pack`).
pub struct PackIndex {
    pub library_id: u16,
    pub cat_names: Vec<String>,
    pub sorted_categories: Vec<String>,
    pub category_sets: Vec<Vec<u16>>,
    pub records: Vec<PackRecord>,
    pub extra: Vec<ExtraMeta>,
    pub motion: Vec<MotionRef>,
    pub strings: String,
    /// Icon indices in display order (featured specimens first for curated sets).
    pub display_order: Vec<u32>,
    /// Lazily built normalized search haystack per icon index (zero cost when not searching).
    haystacks: OnceLock<Vec<String>>,
    /// Precomputed `opening_icon` index in `records`.
    pub opening_index: Option<u32>,
}

impl PackIndex {
    pub fn name(&self, idx: u32) -> &str {
        let r = self.records[idx as usize];
        let start = r.name_off as usize;
        &self.strings[start..start + r.name_len as usize]
    }

    pub fn find_by_name(&self, target: &str) -> Option<u32> {
        self.records
            .binary_search_by(|r| {
                let start = r.name_off as usize;
                self.strings[start..start + r.name_len as usize].cmp(target)
            })
            .ok()
            .map(|i| i as u32)
            .or_else(|| (0..self.records.len() as u32).find(|&idx| self.name(idx) == target))
    }

    pub fn primary_category(&self, idx: u32) -> &str {
        let r = self.records[idx as usize];
        if let Some(set) = self.category_sets.get(r.cat_set_id as usize)
            && let Some(&first) = set.first()
            && let Some(name) = self.cat_names.get(first as usize)
        {
            return name.as_str();
        }
        let fallback = MANIFEST[self.library_id as usize].category.as_str();
        if fallback.is_empty() {
            "general"
        } else {
            fallback
        }
    }

    pub fn has_category(&self, idx: u32, cat: &str) -> bool {
        let r = self.records[idx as usize];
        if let Some(set) = self.category_sets.get(r.cat_set_id as usize)
            && !set.is_empty()
        {
            return set.iter().any(|&cid| {
                self.cat_names
                    .get(cid as usize)
                    .is_some_and(|n| n.eq_ignore_ascii_case(cat))
            });
        }
        MANIFEST[self.library_id as usize]
            .category
            .eq_ignore_ascii_case(cat)
    }

    pub fn tone(&self, idx: u32) -> Option<&str> {
        let ex = self.extra.get(idx as usize)?;
        if ex.tone_len == 0 {
            return None;
        }
        let start = ex.tone_off as usize;
        Some(&self.strings[start..start + ex.tone_len as usize])
    }

    /// Lazily constructs and caches multilingual normalized search haystacks on first query.
    pub fn haystacks(&self) -> &[String] {
        self.haystacks.get_or_init(|| {
            let mut builder = crate::search::IndexBuilder::default();
            let mut out = Vec::with_capacity(self.records.len());
            for (i, r) in self.records.iter().enumerate() {
                let name =
                    &self.strings[r.name_off as usize..r.name_off as usize + r.name_len as usize];
                let mut raw = String::with_capacity(name.len() + 48);
                raw.push_str(name);
                if let Some(set) = self.category_sets.get(r.cat_set_id as usize) {
                    for &cid in set {
                        if let Some(c) = self.cat_names.get(cid as usize) {
                            raw.push(' ');
                            raw.push_str(c);
                        }
                    }
                }
                if let Some(ex) = self.extra.get(i)
                    && ex.tags_len > 0
                {
                    raw.push(' ');
                    raw.push_str(
                        &self.strings
                            [ex.tags_off as usize..ex.tags_off as usize + ex.tags_len as usize],
                    );
                }
                out.push(builder.build(name, &raw));
            }
            out
        })
    }
}

/// One entry inside a compact `packs/semantic/<key>.pack` micro-bundle.
#[derive(Clone, Copy, Debug)]
pub struct SemanticEntry {
    pub flags: u8,
    pub tone_off: u32,
    pub tone_len: u32,
    pub raw_off: u32,
    pub raw_len: u32,
    #[allow(dead_code)]
    pub still_off: u32,
    #[allow(dead_code)]
    pub still_len: u32,
}

impl SemanticEntry {
    #[cfg(test)]
    pub const fn is_animated(self) -> bool {
        (self.flags & 1) != 0
    }

    pub const fn loops(self) -> bool {
        (self.flags & 2) != 0
    }
}

/// Decoded semantic micro-bundle holding all static or animated icons
/// for one curated set in a single solid Zstd payload.
pub struct SemanticPack {
    pub kind: CollectionKind,
    pub entries: Vec<SemanticEntry>,
    pub blob: Arc<[u8]>,
}

impl SemanticPack {
    pub fn raw_bytes(&self, index: usize) -> Option<&[u8]> {
        let e = *self.entries.get(index)?;
        let start = e.raw_off as usize;
        Some(&self.blob[start..start + e.raw_len as usize])
    }

    pub fn motion_bytes(&self, index: usize) -> Option<&[u8]> {
        let e = *self.entries.get(index)?;
        if e.still_len == 0 {
            return None;
        }
        let start = e.still_off as usize;
        Some(&self.blob[start..start + e.still_len as usize])
    }

    pub fn tone(&self, index: usize) -> Option<&str> {
        let e = *self.entries.get(index)?;
        if e.tone_len == 0 {
            return None;
        }
        let start = e.tone_off as usize;
        std::str::from_utf8(&self.blob[start..start + e.tone_len as usize]).ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ChunkKey {
    library_id: u16,
    is_motion: bool,
    chunk_id: u16,
}

#[derive(Default)]
struct CompressedChunkLru {
    entries: HashMap<ChunkKey, (Arc<[u8]>, u64)>,
    tick: u64,
    total_bytes: usize,
}

impl CompressedChunkLru {
    fn get(&mut self, key: ChunkKey) -> Option<Arc<[u8]>> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(&key)?;
        entry.1 = tick;
        Some(entry.0.clone())
    }

    fn contains(&self, key: ChunkKey) -> bool {
        self.entries.contains_key(&key)
    }

    fn insert(&mut self, key: ChunkKey, data: Arc<[u8]>) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        if let Some((prev, _)) = self.entries.insert(key, (data.clone(), tick)) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.len());
        }
        self.total_bytes += data.len();

        while self.total_bytes > MAX_COMPRESSED_CHUNK_CACHE_BYTES && self.entries.len() > 8 {
            let Some(&oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, last_used))| *last_used)
                .map(|(k, _)| k)
            else {
                break;
            };
            if let Some((removed, _)) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.len());
            }
        }
    }
}

#[derive(Default)]
struct HotDecodedLru {
    entries: HashMap<ChunkKey, (Arc<[u8]>, u64)>,
    tick: u64,
}

impl HotDecodedLru {
    fn get(&mut self, key: ChunkKey) -> Option<Arc<[u8]>> {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(&key)?;
        entry.1 = tick;
        Some(entry.0.clone())
    }

    fn insert(&mut self, key: ChunkKey, data: Arc<[u8]>) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        self.entries.insert(key, (data, tick));
        while self.entries.len() > MAX_HOT_DECODED_CHUNKS {
            let Some(&oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, last_used))| *last_used)
                .map(|(k, _)| k)
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

/// Compact cross-collection normalized icon name index loaded on demand from
/// `packs/global-search.pack` (~930 KB Zstd for all 267 sets / 475k icons).
pub struct GlobalSearchIndex {
    spans: Vec<(u32, u32)>,
    blob: String,
}

impl GlobalSearchIndex {
    /// Counts matching icons per collection for a parsed query and icon-level motion filter.
    pub fn count_matches(
        &self,
        query: &crate::search::ExpandedQuery,
        motion_filter: crate::model::MotionFilter,
    ) -> Vec<usize> {
        let mut counts = vec![0usize; self.spans.len()];
        if query.is_empty() {
            return counts;
        }
        for (lib_idx, &(off, len)) in self.spans.iter().enumerate() {
            let start = off as usize;
            let section = &self.blob[start..start + len as usize];
            if section.is_empty() {
                continue;
            }
            let mut matched = 0usize;
            for raw_line in section.split('\n') {
                let (is_animated, line) = match raw_line.strip_prefix('\x01') {
                    Some(rest) => (true, rest),
                    None => (false, raw_line),
                };
                if !motion_filter.matches_flag(is_animated) {
                    continue;
                }
                if query.matches_name(line) {
                    matched += 1;
                }
            }
            counts[lib_idx] = matched;
        }
        counts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FetchPriority {
    High,
    Low,
}

enum ScheduledJob {
    Index {
        signals: StoreSignals,
        library_id: u16,
        uri: String,
        prefetch_first_chunk: bool,
        attempt: usize,
        guard: InflightGuard,
    },
    Chunk {
        signals: StoreSignals,
        ck: ChunkKey,
        uri: String,
        attempt: usize,
        guard: InflightGuard,
    },
    SemanticPack {
        signals: StoreSignals,
        key: String,
        uri: String,
        attempt: usize,
        guard: InflightGuard,
    },
    GlobalSearch {
        signals: StoreSignals,
        uri: String,
        guard: InflightGuard,
    },
    License {
        signals: StoreSignals,
        key: String,
        uri: String,
        guard: InflightGuard,
    },
}

struct QueuedJob {
    library_hint: Option<u16>,
    job: ScheduledJob,
}

#[derive(Default)]
struct StoreInner {
    indexes: HashMap<u16, Arc<PackIndex>>,
    index_failed: HashSet<u16>,
    compressed_chunks: CompressedChunkLru,
    decoded_chunks: HotDecodedLru,
    chunk_failed: HashSet<ChunkKey>,
    semantic_packs: HashMap<String, Arc<SemanticPack>>,
    semantic_failed: HashSet<String>,
    licenses: HashMap<String, Arc<LicenseDocument>>,
    license_failed: HashSet<String>,
    global_search: Option<Arc<GlobalSearchIndex>>,
    global_search_failed: bool,
    inflight: HashSet<String>,
    active_fetches: usize,
    high_queue: VecDeque<QueuedJob>,
    low_queue: VecDeque<QueuedJob>,
}

static STORE: LazyLock<Mutex<StoreInner>> = LazyLock::new(|| Mutex::new(StoreInner::default()));

struct InflightGuard(String);

impl Drop for InflightGuard {
    fn drop(&mut self) {
        clear_inflight(&self.0);
    }
}

struct ActiveFetchSlot;

impl Drop for ActiveFetchSlot {
    fn drop(&mut self) {
        let next = {
            let mut guard = STORE.lock().unwrap();
            guard.active_fetches = guard.active_fetches.saturating_sub(1);
            pop_next_job(&mut guard)
        };
        if let Some(job) = next {
            dispatch_job(job);
        }
    }
}

fn pop_next_job(store: &mut StoreInner) -> Option<ScheduledJob> {
    if store.active_fetches >= MAX_CONCURRENT_FETCHES {
        return None;
    }
    let queued = store
        .high_queue
        .pop_front()
        .or_else(|| store.low_queue.pop_front())?;
    store.active_fetches += 1;
    Some(queued.job)
}

fn schedule_job(priority: FetchPriority, library_hint: Option<u16>, job: ScheduledJob) {
    let to_run = {
        let mut store = STORE.lock().unwrap();
        if store.active_fetches < MAX_CONCURRENT_FETCHES {
            store.active_fetches += 1;
            Some(job)
        } else {
            let q = QueuedJob { library_hint, job };
            match priority {
                FetchPriority::High => store.high_queue.push_back(q),
                FetchPriority::Low => store.low_queue.push_back(q),
            }
            None
        }
    };
    if let Some(job) = to_run {
        dispatch_job(job);
    }
}

fn dispatch_job(job: ScheduledJob) {
    match job {
        ScheduledJob::Index {
            signals,
            library_id,
            uri,
            prefetch_first_chunk,
            attempt,
            guard,
        } => {
            signals.spawn_root(async move {
                let _slot = ActiveFetchSlot;
                let result = fetch(uri.as_str()).await;
                let loaded = result
                    .ok()
                    .filter(|resp| resp.ok())
                    .and_then(|resp| parse_index_pack(library_id, &resp.body).ok());
                if let Some(parsed) = loaded {
                    let first_chunk = parsed
                        .opening_index
                        .or_else(|| parsed.display_order.first().copied())
                        .map(|i| parsed.records[i as usize].chunk_id);
                    {
                        let mut store = STORE.lock().unwrap();
                        store.indexes.insert(library_id, Arc::new(parsed));
                        store.index_failed.remove(&library_id);
                    }
                    drop(guard);
                    signals.index_rev.update(|v| *v += 1);
                    if prefetch_first_chunk && let Some(cid) = first_chunk {
                        let _ = signals.get_or_fetch_chunk(library_id, cid);
                    }
                    return;
                }
                if let Some(&delay_ms) = INDEX_RETRY_BACKOFFS_MS.get(attempt) {
                    let uri_next = uri.clone();
                    signals.owner.run(|| {
                        set_timeout(std::time::Duration::from_millis(delay_ms), move || {
                            schedule_job(
                                FetchPriority::High,
                                Some(library_id),
                                ScheduledJob::Index {
                                    signals,
                                    library_id,
                                    uri: uri_next,
                                    prefetch_first_chunk,
                                    attempt: attempt + 1,
                                    guard,
                                },
                            );
                        });
                    });
                    return;
                }
                STORE.lock().unwrap().index_failed.insert(library_id);
                drop(guard);
                signals.index_rev.update(|v| *v += 1);
            });
        }
        ScheduledJob::Chunk {
            signals,
            ck,
            uri,
            attempt,
            guard,
        } => {
            signals.spawn_root(async move {
                let _slot = ActiveFetchSlot;
                let result = fetch(uri.as_str()).await;
                if let Ok(resp) = result
                    && resp.ok()
                    && let Ok(decoded) = decompress_zstd(&resp.body)
                {
                    let compressed: Arc<[u8]> = Arc::from(resp.body);
                    let decoded: Arc<[u8]> = Arc::from(decoded);
                    {
                        let mut store = STORE.lock().unwrap();
                        store.compressed_chunks.insert(ck, compressed);
                        store.decoded_chunks.insert(ck, decoded);
                        store.chunk_failed.remove(&ck);
                    }
                    drop(guard);
                    signals.chunk_rev.update(|v| *v += 1);
                    return;
                }
                if let Some(&delay_ms) = CHUNK_RETRY_BACKOFFS_MS.get(attempt) {
                    let uri_next = uri.clone();
                    signals.owner.run(|| {
                        set_timeout(std::time::Duration::from_millis(delay_ms), move || {
                            schedule_job(
                                FetchPriority::High,
                                Some(ck.library_id),
                                ScheduledJob::Chunk {
                                    signals,
                                    ck,
                                    uri: uri_next,
                                    attempt: attempt + 1,
                                    guard,
                                },
                            );
                        });
                    });
                    return;
                }
                STORE.lock().unwrap().chunk_failed.insert(ck);
                drop(guard);
                signals.chunk_rev.update(|v| *v += 1);
            });
        }
        ScheduledJob::SemanticPack {
            signals,
            key,
            uri,
            attempt,
            guard,
        } => {
            signals.spawn_root(async move {
                let _slot = ActiveFetchSlot;
                let result = fetch(uri.as_str()).await;
                let loaded = result
                    .ok()
                    .filter(|resp| resp.ok())
                    .and_then(|resp| parse_semantic_pack(&resp.body).ok());
                if let Some(pack) = loaded {
                    {
                        let mut store = STORE.lock().unwrap();
                        store.semantic_packs.insert(key.clone(), Arc::new(pack));
                        store.semantic_failed.remove(&key);
                    }
                    drop(guard);
                    signals.semantic_rev.update(|v| *v += 1);
                    return;
                }
                if let Some(&delay_ms) = INDEX_RETRY_BACKOFFS_MS.get(attempt) {
                    let uri_next = uri.clone();
                    signals.owner.run(|| {
                        set_timeout(std::time::Duration::from_millis(delay_ms), move || {
                            schedule_job(
                                FetchPriority::High,
                                None,
                                ScheduledJob::SemanticPack {
                                    signals,
                                    key,
                                    uri: uri_next,
                                    attempt: attempt + 1,
                                    guard,
                                },
                            );
                        });
                    });
                    return;
                }
                STORE.lock().unwrap().semantic_failed.insert(key);
                drop(guard);
                signals.semantic_rev.update(|v| *v += 1);
            });
        }
        ScheduledJob::GlobalSearch {
            signals,
            uri,
            guard,
        } => {
            signals.spawn_root(async move {
                let _slot = ActiveFetchSlot;
                let result = fetch(uri.as_str()).await;
                let loaded = result
                    .ok()
                    .filter(|resp| resp.ok())
                    .and_then(|resp| parse_global_search_pack(&resp.body).ok());
                match loaded {
                    Some(parsed) => {
                        let mut store = STORE.lock().unwrap();
                        store.global_search = Some(Arc::new(parsed));
                        store.global_search_failed = false;
                    }
                    None => {
                        STORE.lock().unwrap().global_search_failed = true;
                    }
                }
                drop(guard);
                signals.global_search_rev.update(|v| *v += 1);
            });
        }
        ScheduledJob::License {
            signals,
            key,
            uri,
            guard,
        } => {
            signals.spawn_root(async move {
                let _slot = ActiveFetchSlot;
                let result = fetch(uri.as_str()).await;
                let loaded = result
                    .ok()
                    .filter(|resp| resp.ok())
                    .and_then(|resp| decompress_zstd(&resp.body).ok())
                    .and_then(|raw| serde_json::from_slice::<LicenseDocument>(&raw).ok());
                match loaded {
                    Some(doc) => {
                        let mut store = STORE.lock().unwrap();
                        store.licenses.insert(key.clone(), Arc::new(doc));
                        store.license_failed.remove(&key);
                    }
                    None => {
                        STORE.lock().unwrap().license_failed.insert(key);
                    }
                }
                drop(guard);
                signals.license_rev.update(|v| *v += 1);
            });
        }
    }
}

/// Reactive revision signals bumped when async pack fetches complete.
#[derive(Clone, Copy)]
pub struct StoreSignals {
    owner: Owner,
    pub index_rev: Signal<u64>,
    pub chunk_rev: Signal<u64>,
    pub semantic_rev: Signal<u64>,
    pub license_rev: Signal<u64>,
    pub global_search_rev: Signal<u64>,
}

impl StoreSignals {
    pub fn new() -> Self {
        Self {
            owner: Owner::current(),
            index_rev: signal(0),
            chunk_rev: signal(0),
            semantic_rev: signal(0),
            license_rev: signal(0),
            global_search_rev: signal(0),
        }
    }

    fn spawn_root(self, fut: impl std::future::Future<Output = ()> + 'static) {
        self.owner.run(|| {
            spawn(fut);
        });
    }

    /// Drops queued low-priority prefetches belonging to libraries other than `keep_library_id`.
    pub fn cancel_low_priority_for_other_libraries(self, keep_library_id: u16) {
        let dropped: Vec<QueuedJob> = {
            let mut store = STORE.lock().unwrap();
            let mut keep = VecDeque::with_capacity(store.low_queue.len());
            let mut discard = Vec::new();
            while let Some(item) = store.low_queue.pop_front() {
                if item.library_hint == Some(keep_library_id) {
                    keep.push_back(item);
                } else {
                    discard.push(item);
                }
            }
            store.low_queue = keep;
            discard
        };
        // Dropping outside STORE lock so InflightGuard::drop clears `inflight` without deadlock.
        drop(dropped);
    }

    fn get_or_fetch_index_inner(
        self,
        library_id: u16,
        prefetch_first_chunk: bool,
    ) -> Option<Arc<PackIndex>> {
        if let Some(idx) = cached_index(library_id) {
            return Some(idx);
        }
        if index_failed(library_id) {
            return None;
        }
        let key = &MANIFEST[library_id as usize].key;
        let uri = format!("{ASSET_PREFIX}/{key}/index.pack");
        if !mark_inflight(&uri) {
            return None;
        }
        let guard = InflightGuard(uri.clone());
        schedule_job(
            FetchPriority::High,
            Some(library_id),
            ScheduledJob::Index {
                signals: self,
                library_id,
                uri,
                prefetch_first_chunk,
                attempt: 0,
                guard,
            },
        );
        None
    }

    /// Returns the loaded index for `library_id`, or starts fetching it asynchronously
    /// and prefetches its opening chunk for immediate first paint.
    pub fn get_or_fetch_index(self, library_id: u16) -> Option<Arc<PackIndex>> {
        self.get_or_fetch_index_inner(library_id, true)
    }

    /// Clears a previous `index.pack` fetch error for `library_id` and retries downloading.
    pub fn retry_index(self, library_id: u16) {
        STORE.lock().unwrap().index_failed.remove(&library_id);
        self.index_rev.update(|v| *v += 1);
        let _ = self.get_or_fetch_index(library_id);
    }

    fn fetch_chunk_with_priority(
        self,
        library_id: u16,
        is_motion: bool,
        chunk_id: u16,
        priority: FetchPriority,
    ) -> Option<Arc<[u8]>> {
        let ck = ChunkKey {
            library_id,
            is_motion,
            chunk_id,
        };
        let compressed_hit = {
            let mut store = STORE.lock().unwrap();
            if let Some(decoded) = store.decoded_chunks.get(ck) {
                return Some(decoded);
            }
            if let Some(comp) = store.compressed_chunks.get(ck) {
                Some(comp)
            } else if store.chunk_failed.contains(&ck) {
                return None;
            } else {
                None
            }
        };
        if let Some(comp) = compressed_hit {
            if let Ok(decoded) = decompress_zstd(&comp) {
                let decoded: Arc<[u8]> = Arc::from(decoded);
                STORE
                    .lock()
                    .unwrap()
                    .decoded_chunks
                    .insert(ck, decoded.clone());
                return Some(decoded);
            }
        }
        let key = &MANIFEST[library_id as usize].key;
        let kind = if is_motion { "motion" } else { "chunk" };
        let uri = format!("{ASSET_PREFIX}/{key}/{kind}-{chunk_id:03}.bin");
        if !mark_inflight(&uri) {
            return None;
        }
        let guard = InflightGuard(uri.clone());
        schedule_job(
            priority,
            Some(library_id),
            ScheduledJob::Chunk {
                signals: self,
                ck,
                uri,
                attempt: 0,
                guard,
            },
        );
        None
    }

    /// Returns decompressed bytes for `chunk-NNN.bin`, or triggers an async fetch.
    pub fn get_or_fetch_chunk(self, library_id: u16, chunk_id: u16) -> Option<Arc<[u8]>> {
        self.fetch_chunk_with_priority(library_id, false, chunk_id, FetchPriority::High)
    }

    /// Clears failed chunk markers for `library_id` and bumps `chunk_rev` so active views retry.
    pub fn retry_failed_chunks(self, library_id: u16) {
        let removed = {
            let mut guard = STORE.lock().unwrap();
            let before = guard.chunk_failed.len();
            guard.chunk_failed.retain(|ck| ck.library_id != library_id);
            guard.chunk_failed.len() != before
        };
        if removed {
            self.chunk_rev.update(|v| *v += 1);
        }
    }

    /// Quietly prefetches the next sequential payload chunk at low priority.
    pub fn prefetch_next_chunk(self, library_id: u16, chunk_id: u16) {
        let next_id = chunk_id.saturating_add(1);
        let chunk_count = MANIFEST[library_id as usize].chunk_count;
        if usize::from(next_id) >= chunk_count {
            return;
        }
        let ck = ChunkKey {
            library_id,
            is_motion: false,
            chunk_id: next_id,
        };
        if STORE.lock().unwrap().compressed_chunks.contains(ck) {
            return;
        }
        let _ = self.fetch_chunk_with_priority(library_id, false, next_id, FetchPriority::Low);
    }

    /// Returns a cached semantic micro-bundle (`static-<prefix>` or `anim-<prefix>`),
    /// or triggers a single compact HTTP fetch.
    pub fn get_or_fetch_semantic_pack(self, key: &str) -> Option<Arc<SemanticPack>> {
        {
            let store = STORE.lock().unwrap();
            if let Some(pack) = store.semantic_packs.get(key) {
                return Some(pack.clone());
            }
            if store.semantic_failed.contains(key) {
                return None;
            }
        }
        let uri = format!("{ASSET_PREFIX}/semantic/{key}.pack");
        if !mark_inflight(&uri) {
            return None;
        }
        let guard = InflightGuard(uri.clone());
        schedule_job(
            FetchPriority::High,
            None,
            ScheduledJob::SemanticPack {
                signals: self,
                key: key.to_owned(),
                uri,
                attempt: 0,
                guard,
            },
        );
        None
    }

    /// Clears a previous semantic micro-bundle error and retries fetching.
    pub fn retry_semantic_pack(self, key: &str) {
        let removed = STORE.lock().unwrap().semantic_failed.remove(key);
        if removed {
            self.semantic_rev.update(|v| *v += 1);
        }
        let _ = self.get_or_fetch_semantic_pack(key);
    }

    /// Returns the compact cross-collection search index, or fetches `global-search.pack` once.
    pub fn get_or_fetch_global_search(self) -> Option<Arc<GlobalSearchIndex>> {
        if let Some(index) = cached_global_search() {
            return Some(index);
        }
        if global_search_failed() {
            return None;
        }
        let uri = format!("{ASSET_PREFIX}/global-search.pack");
        if !mark_inflight(&uri) {
            return None;
        }
        let guard = InflightGuard(uri.clone());
        schedule_job(
            FetchPriority::High,
            None,
            ScheduledJob::GlobalSearch {
                signals: self,
                uri,
                guard,
            },
        );
        None
    }

    /// Clears a previous `global-search.pack` fetch error and retries downloading.
    pub fn retry_global_search(self) {
        STORE.lock().unwrap().global_search_failed = false;
        self.global_search_rev.update(|v| *v += 1);
        let _ = self.get_or_fetch_global_search();
    }

    /// Returns decompressed bytes for Kubai `motion-NNN.bin`, or triggers an async fetch.
    pub fn get_or_fetch_motion_chunk(self, library_id: u16, chunk_id: u16) -> Option<Arc<[u8]>> {
        self.fetch_chunk_with_priority(library_id, true, chunk_id, FetchPriority::High)
    }

    /// Returns cached license document for `license_key`, or triggers an async fetch.
    pub fn get_or_fetch_license(self, license_key: &str) -> Option<Arc<LicenseDocument>> {
        if let Some(doc) = STORE.lock().unwrap().licenses.get(license_key).cloned() {
            return Some(doc);
        }
        if license_failed(license_key) {
            return None;
        }
        let key_owned = license_key.to_owned();
        let uri = format!("{ASSET_PREFIX}/licenses/{key_owned}.bin");
        if !mark_inflight(&uri) {
            return None;
        }
        let guard = InflightGuard(uri.clone());
        schedule_job(
            FetchPriority::High,
            None,
            ScheduledJob::License {
                signals: self,
                key: key_owned,
                uri,
                guard,
            },
        );
        None
    }

    /// Clears a previous license document fetch error and retries downloading.
    pub fn retry_license(self, license_key: &str) {
        STORE.lock().unwrap().license_failed.remove(license_key);
        self.license_rev.update(|v| *v += 1);
        let _ = self.get_or_fetch_license(license_key);
    }
}

pub fn cached_index(library_id: u16) -> Option<Arc<PackIndex>> {
    STORE.lock().unwrap().indexes.get(&library_id).cloned()
}

pub fn index_failed(library_id: u16) -> bool {
    STORE.lock().unwrap().index_failed.contains(&library_id)
}

pub fn library_has_failed_chunks(library_id: u16) -> bool {
    STORE
        .lock()
        .unwrap()
        .chunk_failed
        .iter()
        .any(|ck| ck.library_id == library_id)
}

pub fn clear_failed_chunk(library_id: u16, is_motion: bool, chunk_id: u16) {
    STORE.lock().unwrap().chunk_failed.remove(&ChunkKey {
        library_id,
        is_motion,
        chunk_id,
    });
}

pub fn license_failed(license_key: &str) -> bool {
    STORE.lock().unwrap().license_failed.contains(license_key)
}

pub fn cached_global_search() -> Option<Arc<GlobalSearchIndex>> {
    STORE.lock().unwrap().global_search.clone()
}

pub fn global_search_failed() -> bool {
    STORE.lock().unwrap().global_search_failed
}

#[cfg(test)]
pub fn cached_license(license_key: &str) -> Option<Arc<LicenseDocument>> {
    STORE.lock().unwrap().licenses.get(license_key).cloned()
}

fn mark_inflight(uri: &str) -> bool {
    STORE.lock().unwrap().inflight.insert(uri.to_owned())
}

fn clear_inflight(uri: &str) {
    STORE.lock().unwrap().inflight.remove(uri);
}

/// Decompresses a Zstd frame in pure Rust (works identically on native and `wasm32`).
pub fn decompress_zstd(bytes: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(bytes)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    let mut out = Vec::with_capacity(bytes.len().saturating_mul(3).max(256));
    decoder.read_to_end(&mut out)?;
    Ok(out)
}

fn read_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let slice = b
        .get(off..off + 2)
        .ok_or_else(|| "unexpected EOF reading u16".to_owned())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let slice = b
        .get(off..off + 4)
        .ok_or_else(|| "unexpected EOF reading u32".to_owned())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_varint(b: &[u8], pos: &mut usize) -> Result<u32, String> {
    let mut result: u32 = 0;
    let mut shift: u32 = 0;
    loop {
        let byte = *b
            .get(*pos)
            .ok_or_else(|| "unexpected EOF reading varint".to_owned())?;
        *pos += 1;
        result |= u32::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 35 {
            return Err("varint overflow".to_owned());
        }
    }
}

fn read_zigzag(b: &[u8], pos: &mut usize) -> Result<i32, String> {
    let v = read_varint(b, pos)?;
    Ok(((v >> 1) as i32) ^ -((v & 1) as i32))
}

pub fn parse_global_search_pack(compressed: &[u8]) -> Result<GlobalSearchIndex, String> {
    let buf = decompress_zstd(compressed).map_err(|e| e.to_string())?;
    if buf.len() < 8 || &buf[0..4] != b"NGS2" {
        return Err("invalid global-search.pack v2 header".into());
    }
    let count = read_u32(&buf, 4)? as usize;
    let mut pos = 8;
    let mut spans = Vec::with_capacity(count);
    let mut blob = String::with_capacity(buf.len().saturating_mul(2));
    let mut prev_line: Vec<u8> = Vec::new();
    let mut cur_line: Vec<u8> = Vec::new();

    for _ in 0..count {
        let line_count = read_varint(&buf, &mut pos)? as usize;
        let sec_start = u32::try_from(blob.len()).map_err(|_| "global-search.pack overflow")?;
        prev_line.clear();
        for idx in 0..line_count {
            let prefix = read_varint(&buf, &mut pos)? as usize;
            let suffix_len = read_varint(&buf, &mut pos)? as usize;
            let Some(end) = pos.checked_add(suffix_len) else {
                return Err("corrupt front-coded global-search line".into());
            };
            if prefix > prev_line.len() || end > buf.len() {
                return Err("corrupt front-coded global-search line".into());
            }
            cur_line.clear();
            cur_line.extend_from_slice(&prev_line[..prefix]);
            cur_line.extend_from_slice(&buf[pos..end]);
            pos = end;
            if idx > 0 {
                blob.push('\n');
            }
            let s = std::str::from_utf8(&cur_line)
                .map_err(|e| format!("invalid UTF-8 in global-search.pack: {e}"))?;
            blob.push_str(s);
            std::mem::swap(&mut prev_line, &mut cur_line);
        }
        let sec_end = u32::try_from(blob.len()).map_err(|_| "global-search.pack overflow")?;
        spans.push((sec_start, sec_end - sec_start));
    }

    Ok(GlobalSearchIndex { spans, blob })
}

pub fn parse_semantic_pack(compressed: &[u8]) -> Result<SemanticPack, String> {
    let buf = decompress_zstd(compressed).map_err(|e| e.to_string())?;
    if buf.len() < 7 || &buf[0..4] != b"NSM2" {
        return Err("invalid semantic pack header".into());
    }
    let kind = match buf[4] {
        0 => CollectionKind::Publisher,
        1 => CollectionKind::KubaiLine,
        2 => CollectionKind::KubaiDuotone,
        3 => CollectionKind::KubaiLayered,
        other => return Err(format!("unknown semantic pack kind: {other}")),
    };
    let count = read_u16(&buf, 5)? as usize;
    let mut pos = 7;

    struct RawMeta {
        flags: u8,
        raw_len: u32,
        still_len: u32,
        tone_len: u32,
    }
    let mut metas = Vec::with_capacity(count);
    for _ in 0..count {
        let flags = *buf
            .get(pos)
            .ok_or_else(|| "truncated semantic meta".to_owned())?;
        pos += 1;
        let raw_len = read_varint(&buf, &mut pos)?;
        let still_len = read_varint(&buf, &mut pos)?;
        let tone_len = read_varint(&buf, &mut pos)?;
        metas.push(RawMeta {
            flags,
            raw_len,
            still_len,
            tone_len,
        });
    }

    let data_start = pos;
    let mut cursor = 0u32;
    let mut entries = Vec::with_capacity(count);
    for m in metas {
        let tone_off = cursor;
        cursor = cursor
            .checked_add(m.tone_len)
            .ok_or_else(|| "semantic pack payload length overflow".to_owned())?;
        let raw_off = cursor;
        cursor = cursor
            .checked_add(m.raw_len)
            .ok_or_else(|| "semantic pack payload length overflow".to_owned())?;
        let still_off = cursor;
        cursor = cursor
            .checked_add(m.still_len)
            .ok_or_else(|| "semantic pack payload length overflow".to_owned())?;
        entries.push(SemanticEntry {
            flags: m.flags,
            tone_off,
            tone_len: m.tone_len,
            raw_off,
            raw_len: m.raw_len,
            still_off,
            still_len: m.still_len,
        });
    }
    let payload_end = data_start
        .checked_add(cursor as usize)
        .ok_or_else(|| "truncated semantic pack payload".to_owned())?;
    let payload_slice = buf
        .get(data_start..payload_end)
        .ok_or_else(|| "truncated semantic pack payload".to_owned())?;
    let blob: Arc<[u8]> = Arc::from(payload_slice);
    Ok(SemanticPack {
        kind,
        entries,
        blob,
    })
}

pub fn parse_index_pack(library_id: u16, compressed: &[u8]) -> Result<PackIndex, String> {
    let buf = decompress_zstd(compressed).map_err(|e| e.to_string())?;
    if buf.len() < 21 || &buf[0..4] != b"NIX2" {
        return Err("invalid index.pack v2 header".into());
    }
    let icon_count = read_u32(&buf, 4)? as usize;
    let cat_count = read_u32(&buf, 8)? as usize;
    let cat_set_count = read_u32(&buf, 12)? as usize;
    let has_extra = buf[16] != 0;
    let motion_count = read_u32(&buf, 17)? as usize;
    let mut pos = 21;

    let mut cat_names = Vec::with_capacity(cat_count);
    for _ in 0..cat_count {
        let len = read_varint(&buf, &mut pos)? as usize;
        let end = pos
            .checked_add(len)
            .ok_or_else(|| "truncated category name".to_owned())?;
        let slice = buf
            .get(pos..end)
            .ok_or_else(|| "truncated category name".to_owned())?;
        let s = std::str::from_utf8(slice).map_err(|e| format!("invalid UTF-8 category: {e}"))?;
        cat_names.push(s.to_owned());
        pos = end;
    }

    let mut category_sets = Vec::with_capacity(cat_set_count);
    for _ in 0..cat_set_count {
        let len = read_varint(&buf, &mut pos)? as usize;
        let mut set = Vec::with_capacity(len);
        for _ in 0..len {
            set.push(read_varint(&buf, &mut pos)? as u16);
        }
        category_sets.push(set);
    }

    // Column 1: front-coded icon names.
    let mut strings = String::with_capacity(icon_count.saturating_mul(16));
    let mut name_spans = Vec::with_capacity(icon_count);
    let mut prev_name: Vec<u8> = Vec::new();
    let mut cur_name: Vec<u8> = Vec::new();
    for _ in 0..icon_count {
        let prefix = read_varint(&buf, &mut pos)? as usize;
        let suffix_len = read_varint(&buf, &mut pos)? as usize;
        let Some(end) = pos.checked_add(suffix_len) else {
            return Err("corrupt front-coded icon name".into());
        };
        if prefix > prev_name.len() || end > buf.len() {
            return Err("corrupt front-coded icon name".into());
        }
        cur_name.clear();
        cur_name.extend_from_slice(&prev_name[..prefix]);
        cur_name.extend_from_slice(&buf[pos..end]);
        pos = end;
        let off = u32::try_from(strings.len()).map_err(|_| "index.pack string table overflow")?;
        let s =
            std::str::from_utf8(&cur_name).map_err(|e| format!("invalid UTF-8 icon name: {e}"))?;
        let name_len = u16::try_from(s.len()).map_err(|_| "index.pack icon name too long")?;
        strings.push_str(s);
        name_spans.push((off, name_len));
        std::mem::swap(&mut prev_name, &mut cur_name);
    }

    // Column 2: cat_set_id.
    let mut cat_set_ids = Vec::with_capacity(icon_count);
    for _ in 0..icon_count {
        cat_set_ids.push(read_varint(&buf, &mut pos)? as u16);
    }

    // Column 3: flags.
    let mut flags_col = Vec::with_capacity(icon_count);
    for _ in 0..icon_count {
        flags_col.push(read_varint(&buf, &mut pos)? as u16);
    }

    // Column 4: zigzag-delta chunk_id.
    let mut chunk_ids = Vec::with_capacity(icon_count);
    let mut cur_cid: i32 = 0;
    for _ in 0..icon_count {
        cur_cid = cur_cid
            .checked_add(read_zigzag(&buf, &mut pos)?)
            .ok_or_else(|| "index.pack chunk_id overflow".to_owned())?;
        let cid =
            u16::try_from(cur_cid).map_err(|_| "index.pack chunk_id out of range".to_owned())?;
        chunk_ids.push(cid);
    }

    // Column 5: raw_len.
    let mut raw_lens = Vec::with_capacity(icon_count);
    for _ in 0..icon_count {
        raw_lens.push(read_varint(&buf, &mut pos)?);
    }

    // Column 6: sparse static_len (bit 3 of flags).
    let mut static_lens = vec![0u32; icon_count];
    for (i, &flags) in flags_col.iter().enumerate() {
        if (flags & 8) != 0 {
            static_lens[i] = read_varint(&buf, &mut pos)?;
        }
    }

    let mut extra = Vec::new();
    if has_extra {
        let mut tags_spans = Vec::with_capacity(icon_count);
        for _ in 0..icon_count {
            let len = read_varint(&buf, &mut pos)? as usize;
            let end = pos
                .checked_add(len)
                .ok_or_else(|| "truncated extra tags".to_owned())?;
            let slice = buf
                .get(pos..end)
                .ok_or_else(|| "truncated extra tags".to_owned())?;
            let off =
                u32::try_from(strings.len()).map_err(|_| "index.pack string table overflow")?;
            let s = std::str::from_utf8(slice).map_err(|e| format!("invalid UTF-8 tags: {e}"))?;
            let tags_len = u16::try_from(len).map_err(|_| "index.pack tags too long")?;
            strings.push_str(s);
            tags_spans.push((off, tags_len));
            pos = end;
        }
        extra.reserve(icon_count);
        for &(tags_off, tags_len) in &tags_spans {
            let len = read_varint(&buf, &mut pos)? as usize;
            let end = pos
                .checked_add(len)
                .ok_or_else(|| "truncated extra tone".to_owned())?;
            let slice = buf
                .get(pos..end)
                .ok_or_else(|| "truncated extra tone".to_owned())?;
            let tone_off =
                u32::try_from(strings.len()).map_err(|_| "index.pack string table overflow")?;
            let s = std::str::from_utf8(slice).map_err(|e| format!("invalid UTF-8 tone: {e}"))?;
            let tone_len = u16::try_from(len).map_err(|_| "index.pack tone too long")?;
            strings.push_str(s);
            extra.push(ExtraMeta {
                tags_off,
                tags_len,
                tone_off,
                tone_len,
            });
            pos = end;
        }
    }

    let mut motion = Vec::with_capacity(motion_count);
    if motion_count > 0 {
        let mut m_cids = Vec::with_capacity(motion_count);
        let mut cur_mcid: i32 = 0;
        for _ in 0..motion_count {
            cur_mcid = cur_mcid
                .checked_add(read_zigzag(&buf, &mut pos)?)
                .ok_or_else(|| "index.pack motion chunk_id overflow".to_owned())?;
            let cid = u16::try_from(cur_mcid)
                .map_err(|_| "index.pack motion chunk_id out of range".to_owned())?;
            m_cids.push(cid);
        }
        for &chunk_id in &m_cids {
            let len = read_varint(&buf, &mut pos)?;
            motion.push(MotionRef {
                chunk_id,
                off: 0,
                len,
            });
        }
    }

    let mut records = Vec::with_capacity(icon_count);
    for i in 0..icon_count {
        let (name_off, name_len) = name_spans[i];
        records.push(PackRecord {
            name_off,
            name_len,
            cat_set_id: cat_set_ids[i],
            flags: flags_col[i],
            chunk_id: chunk_ids[i],
            raw_off: 0,
            raw_len: raw_lens[i],
            static_off: 0,
            static_len: static_lens[i],
        });
    }

    let mut sorted_categories = cat_names.clone();
    let entry = &MANIFEST[library_id as usize];
    if sorted_categories.is_empty() && !entry.category.is_empty() {
        sorted_categories.push(entry.category.clone());
    }
    sorted_categories.sort();
    sorted_categories.dedup();

    // Display order: featured specimens first for curated sets, record order for all others.
    let prioritize_featured = entry.key == "lucide" || entry.kind != CollectionKind::Publisher;
    let mut display_order: Vec<u32> = (0..icon_count as u32).collect();
    if prioritize_featured {
        display_order.sort_by(|&a, &b| {
            let na = &strings[records[a as usize].name_off as usize
                ..records[a as usize].name_off as usize + records[a as usize].name_len as usize];
            let nb = &strings[records[b as usize].name_off as usize
                ..records[b as usize].name_off as usize + records[b as usize].name_len as usize];
            let pa = FEATURED_SPECIMENS
                .iter()
                .position(|&f| f == na)
                .unwrap_or(FEATURED_SPECIMENS.len());
            let pb = FEATURED_SPECIMENS
                .iter()
                .position(|&f| f == nb)
                .unwrap_or(FEATURED_SPECIMENS.len());
            pa.cmp(&pb).then_with(|| na.cmp(nb))
        });
    }

    // Reconstruct raw_off, static_off, and motion_off deterministically in display_order.
    let mut chunk_cursors: Vec<u32> = Vec::new();
    for &idx in &display_order {
        let rec = &mut records[idx as usize];
        let cid = rec.chunk_id as usize;
        if cid >= chunk_cursors.len() {
            chunk_cursors.resize(cid + 1, 0);
        }
        rec.raw_off = chunk_cursors[cid];
        chunk_cursors[cid] = chunk_cursors[cid]
            .checked_add(rec.raw_len)
            .ok_or_else(|| "index.pack chunk offset overflow".to_owned())?;
        if rec.static_len > 0 {
            rec.static_off = chunk_cursors[cid];
            chunk_cursors[cid] = chunk_cursors[cid]
                .checked_add(rec.static_len)
                .ok_or_else(|| "index.pack static offset overflow".to_owned())?;
        }
    }
    if !motion.is_empty() {
        let mut motion_cursors: Vec<u32> = Vec::new();
        for &idx in &display_order {
            if let Some(mref) = motion.get_mut(idx as usize) {
                let mcid = mref.chunk_id as usize;
                if mcid >= motion_cursors.len() {
                    motion_cursors.resize(mcid + 1, 0);
                }
                mref.off = motion_cursors[mcid];
                motion_cursors[mcid] = motion_cursors[mcid]
                    .checked_add(mref.len)
                    .ok_or_else(|| "index.pack motion offset overflow".to_owned())?;
            }
        }
    }

    let opening_index = if !entry.opening_icon.is_empty() {
        (0..icon_count as u32)
            .find(|&i| {
                let r = records[i as usize];
                &strings[r.name_off as usize..r.name_off as usize + r.name_len as usize]
                    == entry.opening_icon.as_str()
            })
            .or_else(|| display_order.first().copied())
    } else {
        display_order.first().copied()
    };

    Ok(PackIndex {
        library_id,
        cat_names,
        sorted_categories,
        category_sets,
        records,
        extra,
        motion,
        strings,
        display_order,
        haystacks: OnceLock::new(),
        opening_index,
    })
}

/// Synchronous disk loaders for `cargo test` (outside a running NSH host).
#[cfg(test)]
pub fn load_index_sync(library_id: u16) -> Arc<PackIndex> {
    if let Some(idx) = cached_index(library_id) {
        return idx;
    }
    let key = &MANIFEST[library_id as usize].key;
    let path = format!(
        "{}/assets/packs/{key}/index.pack",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("missing {path} (run `cargo xtask website build-packs`): {e}"));
    let parsed = Arc::new(parse_index_pack(library_id, &bytes).expect("valid index.pack"));
    STORE
        .lock()
        .unwrap()
        .indexes
        .insert(library_id, parsed.clone());
    parsed
}

#[cfg(test)]
pub fn load_chunk_sync(library_id: u16, is_motion: bool, chunk_id: u16) -> Arc<[u8]> {
    let ck = ChunkKey {
        library_id,
        is_motion,
        chunk_id,
    };
    if let Some(bytes) = STORE.lock().unwrap().decoded_chunks.get(ck) {
        return bytes;
    }
    let key = &MANIFEST[library_id as usize].key;
    let kind = if is_motion { "motion" } else { "chunk" };
    let path = format!(
        "{}/assets/packs/{key}/{kind}-{chunk_id:03}.bin",
        env!("CARGO_MANIFEST_DIR")
    );
    let compressed = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("missing {path} (run `cargo xtask website build-packs`): {e}"));
    let decoded: Arc<[u8]> = Arc::from(decompress_zstd(&compressed).expect("valid zstd chunk"));
    let mut store = STORE.lock().unwrap();
    store.compressed_chunks.insert(ck, Arc::from(compressed));
    store.decoded_chunks.insert(ck, decoded.clone());
    decoded
}

#[cfg(test)]
pub fn load_semantic_pack_sync(key: &str) -> Arc<SemanticPack> {
    if let Some(pack) = STORE.lock().unwrap().semantic_packs.get(key) {
        return pack.clone();
    }
    let path = format!(
        "{}/assets/packs/semantic/{key}.pack",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("missing {path} (run `cargo xtask website build-packs`): {e}"));
    let parsed = Arc::new(parse_semantic_pack(&bytes).expect("valid semantic pack"));
    STORE
        .lock()
        .unwrap()
        .semantic_packs
        .insert(key.to_owned(), parsed.clone());
    parsed
}

#[cfg(test)]
pub fn load_license_sync(license_key: &str) -> Arc<LicenseDocument> {
    if let Some(doc) = cached_license(license_key) {
        return doc;
    }
    let path = format!(
        "{}/assets/packs/licenses/{license_key}.bin",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("missing {path} (run `cargo xtask website build-packs`): {e}"));
    let raw = decompress_zstd(&bytes).expect("valid license zstd");
    let doc: Arc<LicenseDocument> = Arc::new(serde_json::from_slice(&raw).expect("valid JSON"));
    STORE
        .lock()
        .unwrap()
        .licenses
        .insert(license_key.to_owned(), doc.clone());
    doc
}

#[cfg(test)]
pub fn load_global_search_sync() -> Arc<GlobalSearchIndex> {
    if let Some(index) = cached_global_search() {
        return index;
    }
    let path = format!(
        "{}/assets/packs/global-search.pack",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("missing {path} (run `cargo xtask website build-packs`): {e}"));
    let parsed = Arc::new(parse_global_search_pack(&bytes).expect("valid global-search.pack"));
    STORE.lock().unwrap().global_search = Some(parsed.clone());
    parsed
}

#[cfg(test)]
mod parser_tests {
    use super::*;

    fn zstd_raw_block(raw: &[u8]) -> Vec<u8> {
        // Minimal valid Zstd frame containing a single uncompressed (Raw) block.
        assert!(raw.len() < (1 << 21));
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD, 0x20, raw.len() as u8];
        if raw.len() > 255 {
            // Fall back to 2-byte FCS when needed.
            frame[4] = 0x60;
            frame.pop();
            let adj = (raw.len() - 256) as u16;
            frame.extend_from_slice(&adj.to_le_bytes());
        }
        let header: u32 = ((raw.len() as u32) << 3) | 1; // Last_Block = 1, Block_Type = 0 (Raw)
        frame.extend_from_slice(&header.to_le_bytes()[..3]);
        frame.extend_from_slice(raw);
        frame
    }

    #[test]
    fn pack_v2_parsers_reject_overflowing_and_truncated_lengths_without_panicking() {
        // NSM2 with two entries whose tone_len sum overflows u32.
        let mut nsm = Vec::new();
        nsm.extend_from_slice(b"NSM2");
        nsm.push(0); // Publisher
        nsm.extend_from_slice(&2u16.to_le_bytes());
        // Entry 0: flags=0, raw_len=0, still_len=0, tone_len=u32::MAX
        nsm.extend_from_slice(&[0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0x0f]);
        // Entry 1: flags=0, raw_len=1, still_len=0, tone_len=0
        nsm.extend_from_slice(&[0, 1, 0, 0]);
        assert!(parse_semantic_pack(&zstd_raw_block(&nsm)).is_err());

        // NSM2 with single entry whose cursor = u32::MAX (would overflow data_start + cursor on wasm32).
        let mut nsm_max = Vec::new();
        nsm_max.extend_from_slice(b"NSM2");
        nsm_max.push(0);
        nsm_max.extend_from_slice(&1u16.to_le_bytes());
        nsm_max.extend_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0x0f, 0, 0]);
        assert!(parse_semantic_pack(&zstd_raw_block(&nsm_max)).is_err());

        // NGS2 with suffix_len = u32::MAX.
        let mut ngs = Vec::new();
        ngs.extend_from_slice(b"NGS2");
        ngs.extend_from_slice(&1u32.to_le_bytes());
        ngs.push(1); // line_count = 1
        ngs.push(0); // prefix = 0
        ngs.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x0f]); // suffix_len = u32::MAX
        assert!(parse_global_search_pack(&zstd_raw_block(&ngs)).is_err());

        // NIX2 with category name len = u32::MAX.
        let mut nix = Vec::new();
        nix.extend_from_slice(b"NIX2");
        nix.extend_from_slice(&0u32.to_le_bytes()); // icon_count
        nix.extend_from_slice(&1u32.to_le_bytes()); // cat_count
        nix.extend_from_slice(&0u32.to_le_bytes()); // cat_set_count
        nix.push(0); // has_extra
        nix.extend_from_slice(&0u32.to_le_bytes()); // motion_count
        nix.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0x0f]); // cat len = u32::MAX
        assert!(parse_index_pack(0, &zstd_raw_block(&nix)).is_err());

        // NIX2 with overflowing zigzag chunk_id delta (cur_cid=1000 then + i32::MAX -> i32 overflow).
        let mut nix_cid = Vec::new();
        nix_cid.extend_from_slice(b"NIX2");
        nix_cid.extend_from_slice(&2u32.to_le_bytes()); // icon_count = 2
        nix_cid.extend_from_slice(&0u32.to_le_bytes()); // cat_count
        nix_cid.extend_from_slice(&0u32.to_le_bytes()); // cat_set_count
        nix_cid.push(0); // has_extra
        nix_cid.extend_from_slice(&0u32.to_le_bytes()); // motion_count
        // Col 1: 2 names ("a", "b")
        nix_cid.extend_from_slice(&[0, 1, b'a', 0, 1, b'b']);
        // Col 2: cat_set_ids (0, 0), Col 3: flags (0, 0)
        nix_cid.extend_from_slice(&[0, 0, 0, 0]);
        // Col 4: zigzag(1000) = 2000 (varint: d0 0f), then zigzag(i32::MAX) = 0xFFFFFFFE (fe ff ff ff 0f)
        nix_cid.extend_from_slice(&[0xd0, 0x0f, 0xfe, 0xff, 0xff, 0xff, 0x0f]);
        assert!(parse_index_pack(0, &zstd_raw_block(&nix_cid)).is_err());

        // NIX2 with motion chunk_id i32 overflow (cur_mcid=1 then + i32::MAX).
        let mut nix_mcid = Vec::new();
        nix_mcid.extend_from_slice(b"NIX2");
        nix_mcid.extend_from_slice(&0u32.to_le_bytes()); // icon_count = 0
        nix_mcid.extend_from_slice(&0u32.to_le_bytes()); // cat_count
        nix_mcid.extend_from_slice(&0u32.to_le_bytes()); // cat_set_count
        nix_mcid.push(0); // has_extra
        nix_mcid.extend_from_slice(&2u32.to_le_bytes()); // motion_count = 2
        // Motion chunk_ids: zigzag(1) = 2, then zigzag(i32::MAX) = 0xFFFFFFFE
        nix_mcid.extend_from_slice(&[0x02, 0xfe, 0xff, 0xff, 0xff, 0x0f]);
        assert!(parse_index_pack(0, &zstd_raw_block(&nix_mcid)).is_err());
    }
}
