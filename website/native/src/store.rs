//! Lazy-loading binary pack store with bounded LRU memory cache.
//!
//! Only `manifest.bin` (~20 KB) is embedded in the application binary. Every
//! collection's index (`index.pack`), 512 KB viewport payload chunks
//! (`chunk-NNN.bin`), Kubai motion chunks (`motion-NNN.bin`), and verbatim
//! license documents (`licenses/<key>.bin`) are fetched on demand via NSH's
//! `asset:/` transport (HTTP fetch on Web, direct file read on Desktop/tests).

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
};

use flate2::{Decompress, FlushDecompress, Status};
use nsh_core::prelude::*;
use serde::Deserialize;

const MANIFEST_BYTES: &[u8] = include_bytes!("manifest.bin");
const ASSET_PREFIX: &str = "asset:/@nsh-icons-site/packs";
/// Hard memory ceiling for cached payload & motion chunks inside WASM linear memory.
const MAX_CHUNK_CACHE_BYTES: usize = 48 * 1024 * 1024;
/// Bounded automatic retry delays (ms) when a chunk fetch fails before surfacing an error state.
const CHUNK_RETRY_BACKOFFS_MS: &[u64] = &[600, 1800];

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

/// Global manifest decoded once from `manifest.bin` (~20 KB).
pub static MANIFEST: LazyLock<Vec<CollectionEntry>> = LazyLock::new(|| {
    let raw = inflate_bytes(MANIFEST_BYTES).expect("embedded manifest.bin is valid zlib");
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
    /// Precomputed normalized search haystack per icon index.
    pub haystacks: Vec<String>,
    /// Precomputed `opening_icon` index in `records`.
    pub opening_index: Option<u32>,
}

impl PackIndex {
    pub fn name(&self, idx: u32) -> &str {
        let r = self.records[idx as usize];
        let start = r.name_off as usize;
        &self.strings[start..start + r.name_len as usize]
    }

    pub fn primary_category(&self, idx: u32) -> &str {
        let r = self.records[idx as usize];
        if let Some(set) = self.category_sets.get(r.cat_set_id as usize) {
            if let Some(&first) = set.first() {
                if let Some(name) = self.cat_names.get(first as usize) {
                    return name.as_str();
                }
            }
        }
        MANIFEST[self.library_id as usize].category.as_str()
    }

    pub fn tone(&self, idx: u32) -> Option<&str> {
        let ex = self.extra.get(idx as usize)?;
        if ex.tone_len == 0 {
            return None;
        }
        let start = ex.tone_off as usize;
        Some(&self.strings[start..start + ex.tone_len as usize])
    }

    pub fn has_category(&self, idx: u32, want: &str) -> bool {
        let r = self.records[idx as usize];
        if let Some(set) = self.category_sets.get(r.cat_set_id as usize) {
            if !set.is_empty() {
                return set.iter().any(|&cid| {
                    self.cat_names
                        .get(cid as usize)
                        .is_some_and(|c| c.as_str() == want)
                });
            }
        }
        MANIFEST[self.library_id as usize].category.as_str() == want
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct ChunkKey {
    library_id: u16,
    is_motion: bool,
    chunk_id: u16,
}

#[derive(Default)]
struct LruChunks {
    entries: HashMap<ChunkKey, (Arc<[u8]>, u64)>,
    tick: u64,
    total_bytes: usize,
}

impl LruChunks {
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

        while self.total_bytes > MAX_CHUNK_CACHE_BYTES && self.entries.len() > 4 {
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

/// Compact cross-collection normalized icon name index loaded on demand from
/// `packs/global-search.pack` (~1.5 MB compressed for all 267 sets / 475k icons).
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

#[derive(Default)]
struct StoreInner {
    indexes: HashMap<u16, Arc<PackIndex>>,
    index_failed: HashSet<u16>,
    chunks: LruChunks,
    chunk_failed: HashSet<ChunkKey>,
    licenses: HashMap<String, Arc<LicenseDocument>>,
    license_failed: HashSet<String>,
    global_search: Option<Arc<GlobalSearchIndex>>,
    global_search_failed: bool,
    inflight: HashSet<String>,
}

static STORE: LazyLock<Mutex<StoreInner>> = LazyLock::new(|| Mutex::new(StoreInner::default()));

struct InflightGuard(String);

impl Drop for InflightGuard {
    fn drop(&mut self) {
        clear_inflight(&self.0);
    }
}

/// Reactive revision signals bumped when async pack fetches complete.
#[derive(Clone, Copy)]
pub struct StoreSignals {
    owner: Owner,
    pub index_rev: Signal<u64>,
    pub chunk_rev: Signal<u64>,
    pub license_rev: Signal<u64>,
    pub global_search_rev: Signal<u64>,
}

impl StoreSignals {
    pub fn new() -> Self {
        Self {
            owner: Owner::current(),
            index_rev: signal(0),
            chunk_rev: signal(0),
            license_rev: signal(0),
            global_search_rev: signal(0),
        }
    }

    fn spawn_root(self, fut: impl std::future::Future<Output = ()> + 'static) {
        self.owner.run(|| {
            spawn(fut);
        });
    }

    /// Returns the loaded index for `library_id`, or starts fetching it asynchronously.
    pub fn get_or_fetch_index(self, library_id: u16) -> Option<Arc<PackIndex>> {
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
        self.spawn_root(async move {
            let _guard = InflightGuard(uri.clone());
            let result = fetch(uri.as_str()).await;
            let loaded = result
                .ok()
                .filter(|resp| resp.ok())
                .and_then(|resp| parse_index_pack(library_id, &resp.body).ok());
            match loaded {
                Some(parsed) => {
                    let first_chunk = parsed
                        .opening_index
                        .or_else(|| parsed.display_order.first().copied())
                        .map(|i| parsed.records[i as usize].chunk_id);
                    {
                        let mut guard = STORE.lock().unwrap();
                        guard.indexes.insert(library_id, Arc::new(parsed));
                        guard.index_failed.remove(&library_id);
                    }
                    self.index_rev.update(|v| *v += 1);
                    // Prefetch the opening chunk right away for instant first paint.
                    if let Some(cid) = first_chunk {
                        let _ = self.get_or_fetch_chunk(library_id, cid);
                    }
                }
                None => {
                    STORE.lock().unwrap().index_failed.insert(library_id);
                    self.index_rev.update(|v| *v += 1);
                }
            }
        });
        None
    }

    /// Clears a previous `index.pack` fetch error for `library_id` and retries downloading.
    pub fn retry_index(self, library_id: u16) {
        STORE.lock().unwrap().index_failed.remove(&library_id);
        self.index_rev.update(|v| *v += 1);
        let _ = self.get_or_fetch_index(library_id);
    }

    fn fetch_chunk_with_retry(
        self,
        ck: ChunkKey,
        uri: String,
        attempt: usize,
        guard: InflightGuard,
    ) {
        self.spawn_root(async move {
            let result = fetch(uri.as_str()).await;
            if let Ok(resp) = result
                && resp.ok()
            {
                let data: Arc<[u8]> = Arc::from(resp.body);
                {
                    let mut store = STORE.lock().unwrap();
                    store.chunks.insert(ck, data);
                    store.chunk_failed.remove(&ck);
                }
                drop(guard);
                self.chunk_rev.update(|v| *v += 1);
                return;
            }
            if let Some(&delay_ms) = CHUNK_RETRY_BACKOFFS_MS.get(attempt) {
                let uri_next = uri.clone();
                self.owner.run(|| {
                    set_timeout(std::time::Duration::from_millis(delay_ms), move || {
                        self.fetch_chunk_with_retry(ck, uri_next, attempt + 1, guard);
                    });
                });
                return;
            }
            STORE.lock().unwrap().chunk_failed.insert(ck);
            drop(guard);
            self.chunk_rev.update(|v| *v += 1);
        });
    }

    /// Returns cached bytes for `chunk-NNN.bin`, or triggers an async fetch with bounded retry.
    pub fn get_or_fetch_chunk(self, library_id: u16, chunk_id: u16) -> Option<Arc<[u8]>> {
        let ck = ChunkKey {
            library_id,
            is_motion: false,
            chunk_id,
        };
        {
            let mut guard = STORE.lock().unwrap();
            if let Some(bytes) = guard.chunks.get(ck) {
                return Some(bytes);
            }
            if guard.chunk_failed.contains(&ck) {
                return None;
            }
        }
        let key = &MANIFEST[library_id as usize].key;
        let uri = format!("{ASSET_PREFIX}/{key}/chunk-{chunk_id:03}.bin");
        if !mark_inflight(&uri) {
            return None;
        }
        let inflight_guard = InflightGuard(uri.clone());
        self.fetch_chunk_with_retry(ck, uri, 0, inflight_guard);
        None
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

    /// Quietly prefetches the next sequential payload chunk if it exists and is not yet cached.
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
        if STORE.lock().unwrap().chunks.contains(ck) {
            return;
        }
        let _ = self.get_or_fetch_chunk(library_id, next_id);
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
        self.spawn_root(async move {
            let _guard = InflightGuard(uri.clone());
            let result = fetch(uri.as_str()).await;
            let loaded = result
                .ok()
                .filter(|resp| resp.ok())
                .and_then(|resp| parse_global_search_pack(&resp.body).ok());
            match loaded {
                Some(parsed) => {
                    let mut guard = STORE.lock().unwrap();
                    guard.global_search = Some(Arc::new(parsed));
                    guard.global_search_failed = false;
                }
                None => {
                    STORE.lock().unwrap().global_search_failed = true;
                }
            }
            self.global_search_rev.update(|v| *v += 1);
        });
        None
    }

    /// Clears a previous `global-search.pack` fetch error and retries downloading.
    pub fn retry_global_search(self) {
        STORE.lock().unwrap().global_search_failed = false;
        self.global_search_rev.update(|v| *v += 1);
        let _ = self.get_or_fetch_global_search();
    }

    /// Returns cached bytes for Kubai `motion-NNN.bin`, or triggers an async fetch with bounded retry.
    pub fn get_or_fetch_motion_chunk(self, library_id: u16, chunk_id: u16) -> Option<Arc<[u8]>> {
        let ck = ChunkKey {
            library_id,
            is_motion: true,
            chunk_id,
        };
        {
            let mut guard = STORE.lock().unwrap();
            if let Some(bytes) = guard.chunks.get(ck) {
                return Some(bytes);
            }
            if guard.chunk_failed.contains(&ck) {
                return None;
            }
        }
        let key = &MANIFEST[library_id as usize].key;
        let uri = format!("{ASSET_PREFIX}/{key}/motion-{chunk_id:03}.bin");
        if !mark_inflight(&uri) {
            return None;
        }
        let inflight_guard = InflightGuard(uri.clone());
        self.fetch_chunk_with_retry(ck, uri, 0, inflight_guard);
        None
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
        self.spawn_root(async move {
            let _guard = InflightGuard(uri.clone());
            let result = fetch(uri.as_str()).await;
            let loaded = result
                .ok()
                .filter(|resp| resp.ok())
                .and_then(|resp| inflate_bytes(&resp.body).ok())
                .and_then(|raw| serde_json::from_slice::<LicenseDocument>(&raw).ok());
            match loaded {
                Some(doc) => {
                    let mut guard = STORE.lock().unwrap();
                    guard.licenses.insert(key_owned.clone(), Arc::new(doc));
                    guard.license_failed.remove(&key_owned);
                }
                None => {
                    STORE.lock().unwrap().license_failed.insert(key_owned);
                }
            }
            self.license_rev.update(|v| *v += 1);
        });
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

thread_local! {
    /// Reused zlib decompressor avoids allocating a ~32 KB inflate state per thumbnail.
    static INFLATER: RefCell<Decompress> = RefCell::new(Decompress::new(true));
}

/// Inflates a zlib-compressed byte slice using a reused thread-local decompressor.
pub fn inflate_bytes(bytes: &[u8]) -> Result<Vec<u8>, std::io::Error> {
    INFLATER.with(|cell| {
        let mut decomp = cell.borrow_mut();
        decomp.reset(true);
        let mut out = Vec::with_capacity(bytes.len().saturating_mul(3).max(256));
        loop {
            let in_pos = decomp.total_in() as usize;
            let before_out = out.len();
            let status = decomp
                .decompress_vec(&bytes[in_pos..], &mut out, FlushDecompress::None)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            match status {
                Status::StreamEnd => return Ok(out),
                Status::Ok | Status::BufError => {
                    if out.len() == out.capacity() {
                        out.reserve(out.capacity().max(1024));
                    } else if decomp.total_in() as usize == in_pos && out.len() == before_out {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "truncated zlib stream",
                        ));
                    }
                }
            }
        }
    })
}

pub fn parse_global_search_pack(compressed: &[u8]) -> Result<GlobalSearchIndex, String> {
    let buf = inflate_bytes(compressed).map_err(|e| e.to_string())?;
    if buf.len() < 4 {
        return Err("global-search.pack truncated header".into());
    }
    let count = read_u32(&buf, 0) as usize;
    let body_start = 4 + count * 8;
    if body_start > buf.len() {
        return Err("global-search.pack truncated span table".into());
    }
    let body_len = buf.len() - body_start;
    let mut spans = Vec::with_capacity(count);
    for i in 0..count {
        let base = 4 + i * 8;
        let off = read_u32(&buf, base);
        let len = read_u32(&buf, base + 4);
        if (off as usize).saturating_add(len as usize) > body_len {
            return Err("global-search.pack span out of bounds".into());
        }
        spans.push((off, len));
    }
    let blob = String::from_utf8(buf[body_start..].to_vec())
        .map_err(|e| format!("invalid UTF-8 global-search.pack: {e}"))?;
    Ok(GlobalSearchIndex { spans, blob })
}

/// Inflates a zlib-compressed UTF-8 string.
pub fn inflate_utf8(bytes: &[u8]) -> Result<String, std::io::Error> {
    let raw = inflate_bytes(bytes)?;
    String::from_utf8(raw).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

pub fn parse_index_pack(library_id: u16, compressed: &[u8]) -> Result<PackIndex, String> {
    let buf = inflate_bytes(compressed).map_err(|e| e.to_string())?;
    if buf.len() < 28 {
        return Err("index.pack truncated header".into());
    }
    let icon_count = read_u32(&buf, 0) as usize;
    let cat_count = read_u32(&buf, 4) as usize;
    let cat_set_count = read_u32(&buf, 8) as usize;
    let has_extra = read_u32(&buf, 12) != 0;
    let motion_count = read_u32(&buf, 16) as usize;
    let strings_len = read_u32(&buf, 20) as usize;

    let mut pos = 28;
    let cat_table_start = pos;
    pos += cat_count * 6;

    let mut category_sets = Vec::with_capacity(cat_set_count);
    for _ in 0..cat_set_count {
        let len = read_u16(&buf, pos) as usize;
        pos += 2;
        let mut set = Vec::with_capacity(len);
        for _ in 0..len {
            set.push(read_u16(&buf, pos));
            pos += 2;
        }
        category_sets.push(set);
    }

    let mut records = Vec::with_capacity(icon_count);
    for _ in 0..icon_count {
        records.push(PackRecord {
            name_off: read_u32(&buf, pos),
            name_len: read_u16(&buf, pos + 4),
            cat_set_id: read_u16(&buf, pos + 6),
            flags: read_u16(&buf, pos + 8),
            chunk_id: read_u16(&buf, pos + 10),
            raw_off: read_u32(&buf, pos + 12),
            raw_len: read_u32(&buf, pos + 16),
            static_off: read_u32(&buf, pos + 20),
            static_len: read_u32(&buf, pos + 24),
        });
        pos += 28;
    }

    let mut extra = Vec::new();
    if has_extra {
        extra.reserve(icon_count);
        for _ in 0..icon_count {
            extra.push(ExtraMeta {
                tags_off: read_u32(&buf, pos),
                tags_len: read_u16(&buf, pos + 4),
                tone_off: read_u32(&buf, pos + 6),
                tone_len: read_u16(&buf, pos + 10),
            });
            pos += 12;
        }
    }

    let mut motion = Vec::with_capacity(motion_count);
    for _ in 0..motion_count {
        motion.push(MotionRef {
            chunk_id: read_u16(&buf, pos),
            off: read_u32(&buf, pos + 2),
            len: read_u32(&buf, pos + 6),
        });
        pos += 10;
    }

    if pos + strings_len > buf.len() {
        return Err("index.pack truncated strings blob".into());
    }
    let strings = String::from_utf8(buf[pos..pos + strings_len].to_vec())
        .map_err(|e| format!("invalid UTF-8 strings: {e}"))?;

    let mut cat_names = Vec::with_capacity(cat_count);
    for i in 0..cat_count {
        let base = cat_table_start + i * 6;
        let off = read_u32(&buf, base) as usize;
        let len = read_u16(&buf, base + 4) as usize;
        cat_names.push(strings[off..off + len].to_owned());
    }

    let mut sorted_categories = cat_names.clone();
    let entry = &MANIFEST[library_id as usize];
    if sorted_categories.is_empty() && !entry.category.is_empty() {
        sorted_categories.push(entry.category.clone());
    }
    sorted_categories.sort();
    sorted_categories.dedup();

    // Display order: featured specimens first for curated sets, alphabetical for all.
    let prioritize_featured = entry.key == "lucide" || entry.kind != CollectionKind::Publisher;
    const FEATURED: &[&str] = &[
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
    let mut display_order: Vec<u32> = (0..icon_count as u32).collect();
    if prioritize_featured {
        display_order.sort_by(|&a, &b| {
            let na = &strings[records[a as usize].name_off as usize
                ..records[a as usize].name_off as usize + records[a as usize].name_len as usize];
            let nb = &strings[records[b as usize].name_off as usize
                ..records[b as usize].name_off as usize + records[b as usize].name_len as usize];
            let pa = FEATURED
                .iter()
                .position(|f| *f == na)
                .unwrap_or(FEATURED.len());
            let pb = FEATURED
                .iter()
                .position(|f| *f == nb)
                .unwrap_or(FEATURED.len());
            pa.cmp(&pb).then_with(|| na.cmp(nb))
        });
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

    // Build multilingual normalized search haystacks once per visited collection.
    let mut builder = crate::search::IndexBuilder::default();
    let mut haystacks = Vec::with_capacity(icon_count);
    for i in 0..icon_count {
        let r = records[i];
        let name = &strings[r.name_off as usize..r.name_off as usize + r.name_len as usize];
        let mut raw = String::with_capacity(name.len() + 48);
        raw.push_str(name);
        if let Some(set) = category_sets.get(r.cat_set_id as usize) {
            for &cid in set {
                if let Some(c) = cat_names.get(cid as usize) {
                    raw.push(' ');
                    raw.push_str(c);
                }
            }
        }
        if let Some(ex) = extra.get(i) {
            if ex.tags_len > 0 {
                raw.push(' ');
                raw.push_str(
                    &strings[ex.tags_off as usize..ex.tags_off as usize + ex.tags_len as usize],
                );
            }
        }
        haystacks.push(builder.build(name, &raw));
    }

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
        haystacks,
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
    if let Some(bytes) = STORE.lock().unwrap().chunks.get(ck) {
        return bytes;
    }
    let key = &MANIFEST[library_id as usize].key;
    let kind = if is_motion { "motion" } else { "chunk" };
    let path = format!(
        "{}/assets/packs/{key}/{kind}-{chunk_id:03}.bin",
        env!("CARGO_MANIFEST_DIR")
    );
    let data: Arc<[u8]> = Arc::from(
        std::fs::read(&path)
            .unwrap_or_else(|e| panic!("missing {path} (run `cargo xtask website build-packs`): {e}")),
    );
    STORE.lock().unwrap().chunks.insert(ck, data.clone());
    data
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
    let raw = inflate_bytes(&bytes).expect("valid license zlib");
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
