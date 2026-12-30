use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use nsh_icons_semantic::{AnimatedIconSet, AnimatedSemanticIcon, IconSet, SemanticIcon};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::kubai::motion_codec::{parse_motion_names, unpack_block_archive};
use crate::util::{repo_root, zlib_inflate, zstd_compress};

const VECTOR_CHUNK_LIMIT: usize = 256 * 1024;
const RASTER_CHUNK_LIMIT: usize = 512 * 1024;
const RASTER_AVG_THRESHOLD: usize = 8 * 1024;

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

fn encode_varint(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push(((value & 0x7f) as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn encode_zigzag(out: &mut Vec<u8>, delta: i32) {
    let encoded = ((delta << 1) ^ (delta >> 31)) as u32;
    encode_varint(out, encoded);
}

fn compute_display_order(records: &[PackRecord], prioritize_featured: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..records.len()).collect();
    if prioritize_featured {
        order.sort_by(|&a, &b| {
            let na = records[a].name.as_str();
            let nb = records[b].name.as_str();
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
    order
}

struct PackRecord {
    name: String,
    categories: Vec<String>,
    search_tags: String,
    tone: String,
    raw: Vec<u8>,
    still: Option<Vec<u8>>,
    animated: bool,
    loops: bool,
}

struct PackStats {
    count: usize,
    animated_count: usize,
    chunk_count: usize,
    motion_chunk_count: usize,
    index_bytes: usize,
    payload_bytes: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestCollection {
    key: String,
    kind: String,
    name: String,
    crate_name: String,
    count: usize,
    animated_count: usize,
    opening_icon: String,
    license: String,
    license_key: String,
    license_url: String,
    author: String,
    source: String,
    version: String,
    palette: bool,
    category: String,
    tags: Vec<String>,
    chunk_count: usize,
    motion_chunk_count: usize,
}

#[derive(Serialize)]
struct ManifestDocument {
    collections: Vec<ManifestCollection>,
}

#[derive(Serialize)]
struct LicensePackDocument<'a> {
    obligations: &'a [String],
    text: &'a str,
}

fn extract_bracket_block<'a>(src: &'a str, anchor: &str) -> Result<&'a str, String> {
    let idx = src
        .find(anchor)
        .ok_or_else(|| format!("Anchor not found: {anchor}"))?;
    let start_offset = src[idx + anchor.len() - 1..]
        .find('[')
        .ok_or_else(|| format!("Opening bracket not found for {anchor}"))?;
    let start = idx + anchor.len() - 1 + start_offset;

    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (rel_i, ch) in src[start..].char_indices() {
        if in_str {
            if esc {
                esc = false;
                continue;
            }
            if ch == '\\' {
                esc = true;
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(&src[start + 1..start + rel_i]);
                }
            }
            _ => {}
        }
    }
    Err(format!("Unclosed array for {anchor}"))
}

fn unescape_rust_string_inner(raw: &str) -> Result<String, String> {
    let quoted = format!("\"{raw}\"");
    serde_json::from_str::<String>(&quoted)
        .map_err(|e| format!("failed to parse string literal {quoted}: {e}"))
}

fn parse_rust_strings(block: &str) -> Result<Vec<String>, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#""((?:\\.|[^"\\])*)""#).unwrap());
    let mut out = Vec::new();
    for cap in re.captures_iter(block) {
        out.push(unescape_rust_string_inner(&cap[1])?);
    }
    Ok(out)
}

fn parse_rust_string_arrays(block: &str) -> Result<Vec<Vec<String>>, String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"&\[([^\]]*)\]").unwrap());
    let mut out = Vec::new();
    for cap in re.captures_iter(block) {
        out.push(parse_rust_strings(&cap[1])?);
    }
    Ok(out)
}

struct KubaiMetaItem {
    name: String,
    categories: Vec<String>,
    search_tags: String,
    tone: String,
    loops: bool,
}

fn parse_kubai_meta(file_path: &Path, has_loops: bool) -> Result<Vec<KubaiMetaItem>, String> {
    let src =
        fs::read_to_string(file_path).map_err(|e| format!("read {}: {e}", file_path.display()))?;
    let block = extract_bracket_block(&src, "const META: &[IconMeta] = &[")?;

    let re_item = Regex::new(r"(?s)IconMeta\s*\{(.*?)\},").unwrap();
    let re_name = Regex::new(r#"name:\s*"((?:\\.|[^"\\])*)""#).unwrap();
    let re_label = Regex::new(r#"label:\s*"((?:\\.|[^"\\])*)""#).unwrap();
    let re_cat = Regex::new(r#"category:\s*"((?:\\.|[^"\\])*)""#).unwrap();
    let re_tags = Regex::new(r"tags:\s*&\[([^\]]*)\]").unwrap();
    let re_tone = Regex::new(r#"tone:\s*(None|Some\("((?:\\.|[^"\\]*)*)"\))"#).unwrap();
    let re_loops = Regex::new(r"loops:\s*(true|false)").unwrap();

    let mut items = Vec::new();
    for cap in re_item.captures_iter(block) {
        let body = &cap[1];
        let name = re_name
            .captures(body)
            .ok_or_else(|| format!("Invalid IconMeta name in {}", file_path.display()))?;
        let cat = re_cat
            .captures(body)
            .ok_or_else(|| format!("Invalid IconMeta category in {}", file_path.display()))?;
        let tag_list = match re_tags.captures(body) {
            Some(c) => parse_rust_strings(&c[1])?,
            None => Vec::new(),
        };
        let label_str = match re_label.captures(body) {
            Some(c) => unescape_rust_string_inner(&c[1])?,
            None => String::new(),
        };
        let mut extra_tags = Vec::with_capacity(tag_list.len() + 1);
        if !label_str.is_empty() {
            extra_tags.push(label_str);
        }
        extra_tags.extend(tag_list);

        let tone = match re_tone.captures(body).and_then(|c| c.get(2)) {
            Some(m) => unescape_rust_string_inner(m.as_str())?,
            None => String::new(),
        };
        let loops = if has_loops {
            re_loops.captures(body).is_some_and(|c| &c[1] == "true")
        } else {
            false
        };

        items.push(KubaiMetaItem {
            name: unescape_rust_string_inner(&name[1])?,
            categories: vec![unescape_rust_string_inner(&cat[1])?],
            search_tags: extra_tags.join(" "),
            tone,
            loops,
        });
    }
    Ok(items)
}

fn parse_publisher_category_sets(lib_rs_path: &Path) -> Result<Vec<Vec<String>>, String> {
    let src = fs::read_to_string(lib_rs_path)
        .map_err(|e| format!("read {}: {e}", lib_rs_path.display()))?;
    let block = extract_bracket_block(&src, "const CATEGORY_SETS: &[&[&str]] = &[")?;
    parse_rust_string_arrays(block)
}

fn normalize_global_text(text: &str) -> String {
    static PUNCT_RE: OnceLock<Regex> = OnceLock::new();
    let punct_re =
        PUNCT_RE.get_or_init(|| Regex::new(r"[-_\u{2010}-\u{2014}\u{2212}.,:/\\|]+").unwrap());

    let stripped: String = text
        .nfkd()
        .filter(|&c| !('\u{0300}'..='\u{036f}').contains(&c))
        .collect();
    let lower = stripped.replace('ß', "ss").to_lowercase();
    let replaced = punct_re.replace_all(&lower, " ");
    replaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn build_global_search_line(record: &PackRecord) -> String {
    let mut seen_segments: HashSet<String> = HashSet::new();
    let mut parts: Vec<String> = Vec::new();
    let mut push_segment = |raw: &str| {
        let norm = normalize_global_text(raw);
        if !norm.is_empty() && seen_segments.insert(norm.clone()) {
            parts.push(norm);
        }
    };
    push_segment(&record.name);
    for cat in &record.categories {
        push_segment(cat);
    }
    if !record.search_tags.is_empty() {
        push_segment(&record.search_tags);
    }
    let combined = parts.join(" ");
    if record.animated {
        format!("\x01{combined}")
    } else {
        combined
    }
}

fn write_collection_pack(
    packs_dir: &Path,
    key: &str,
    prioritize_featured: bool,
    records: &[PackRecord],
    motion_records: Option<&[Vec<u8>]>,
    global_search_blobs: &mut Vec<Vec<String>>,
) -> Result<PackStats, String> {
    let search_lines: Vec<String> = records.iter().map(build_global_search_line).collect();
    global_search_blobs.push(search_lines);

    let dir = packs_dir.join(key);
    fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;

    let mut cat_index: HashMap<String, u16> = HashMap::new();
    let mut categories: Vec<String> = Vec::new();
    let mut intern_cat = |cat: &str| -> u16 {
        if let Some(&idx) = cat_index.get(cat) {
            return idx;
        }
        let idx = categories.len() as u16;
        cat_index.insert(cat.to_string(), idx);
        categories.push(cat.to_string());
        idx
    };

    let mut cat_set_index: HashMap<Vec<u16>, u16> = HashMap::new();
    let mut cat_sets: Vec<Vec<u16>> = Vec::new();
    let mut intern_cat_set = |cats: &[String]| -> u16 {
        let ids: Vec<u16> = cats
            .iter()
            .filter(|c| !c.is_empty())
            .map(|c| intern_cat(c))
            .collect();
        if let Some(&idx) = cat_set_index.get(&ids) {
            return idx;
        }
        let idx = cat_sets.len() as u16;
        cat_set_index.insert(ids.clone(), idx);
        cat_sets.push(ids);
        idx
    };

    let total_raw_bytes: usize = records
        .iter()
        .map(|r| r.raw.len() + r.still.as_ref().map_or(0, Vec::len))
        .sum();
    let avg_raw = total_raw_bytes / records.len().max(1);
    let is_raster_heavy = avg_raw > RASTER_AVG_THRESHOLD;
    let chunk_limit = if is_raster_heavy {
        RASTER_CHUNK_LIMIT
    } else {
        VECTOR_CHUNK_LIMIT
    };
    let chunk_zstd_level = if is_raster_heavy { 3 } else { 15 };

    // Pack payload chunks in display order so first paint always hits chunk-000.
    let display_order = compute_display_order(records, prioritize_featured);
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut cur_chunk: Vec<u8> = Vec::new();
    let mut chunk_ids: Vec<u16> = vec![0; records.len()];

    for &rec_idx in &display_order {
        let rec = &records[rec_idx];
        let still_len = rec.still.as_ref().map_or(0, Vec::len);
        let need = rec.raw.len() + still_len;
        if !cur_chunk.is_empty() && cur_chunk.len() + need > chunk_limit {
            chunks.push(std::mem::take(&mut cur_chunk));
        }
        chunk_ids[rec_idx] = chunks.len() as u16;
        cur_chunk.extend_from_slice(&rec.raw);
        if let Some(still) = &rec.still
            && !still.is_empty()
        {
            cur_chunk.extend_from_slice(still);
        }
    }
    if !cur_chunk.is_empty() {
        chunks.push(cur_chunk);
    }

    let mut payload_bytes = 0usize;
    for (i, raw_chunk) in chunks.iter().enumerate() {
        let compressed = zstd_compress(raw_chunk, chunk_zstd_level)?;
        payload_bytes += compressed.len();
        fs::write(dir.join(format!("chunk-{i:03}.bin")), &compressed)
            .map_err(|e| format!("write chunk-{i:03}.bin: {e}"))?;
    }

    let mut motion_chunks: Vec<Vec<u8>> = Vec::new();
    let mut motion_chunk_ids: Vec<u16> = Vec::new();
    let mut motion_lens: Vec<u32> = Vec::new();
    if let Some(mrecs) = motion_records
        && !mrecs.is_empty()
    {
        motion_chunk_ids = vec![0; mrecs.len()];
        motion_lens = mrecs.iter().map(|b| b.len() as u32).collect();
        let mut cur_m: Vec<u8> = Vec::new();
        for &rec_idx in &display_order {
            let buf = &mrecs[rec_idx];
            if !cur_m.is_empty() && cur_m.len() + buf.len() > VECTOR_CHUNK_LIMIT {
                motion_chunks.push(std::mem::take(&mut cur_m));
            }
            motion_chunk_ids[rec_idx] = motion_chunks.len() as u16;
            cur_m.extend_from_slice(buf);
        }
        if !cur_m.is_empty() {
            motion_chunks.push(cur_m);
        }
        for (i, raw_mchunk) in motion_chunks.iter().enumerate() {
            let compressed = zstd_compress(raw_mchunk, 15)?;
            payload_bytes += compressed.len();
            fs::write(dir.join(format!("motion-{i:03}.bin")), &compressed)
                .map_err(|e| format!("write motion-{i:03}.bin: {e}"))?;
        }
    }

    let mut has_extra_meta = false;
    let mut animated_count = 0usize;
    let mut rec_cat_sets = Vec::with_capacity(records.len());
    let mut rec_flags = Vec::with_capacity(records.len());

    for rec in records {
        if !rec.search_tags.is_empty() || !rec.tone.is_empty() {
            has_extra_meta = true;
        }
        rec_cat_sets.push(intern_cat_set(&rec.categories));
        let mut flags: u16 = 0;
        if rec.animated {
            flags |= 1;
            animated_count += 1;
        }
        if rec.loops {
            flags |= 2;
        }
        if !rec.tone.is_empty() {
            flags |= 4;
        }
        if rec.still.as_ref().is_some_and(|s| !s.is_empty()) {
            flags |= 8;
        }
        rec_flags.push(flags);
    }

    // Build columnar, front-coded index.pack v2 (NIX2).
    let mut index_raw = Vec::with_capacity(records.len() * 16 + 256);
    index_raw.extend_from_slice(b"NIX2");
    index_raw.extend_from_slice(&(records.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&(categories.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&(cat_sets.len() as u32).to_le_bytes());
    index_raw.push(u8::from(has_extra_meta));
    index_raw.extend_from_slice(&(motion_lens.len() as u32).to_le_bytes());

    for cat in &categories {
        encode_varint(&mut index_raw, cat.len() as u32);
        index_raw.extend_from_slice(cat.as_bytes());
    }
    for ids in &cat_sets {
        encode_varint(&mut index_raw, ids.len() as u32);
        for &id in ids {
            encode_varint(&mut index_raw, u32::from(id));
        }
    }

    // Column 1: front-coded icon names.
    let mut prev_name: &[u8] = &[];
    for rec in records {
        let name = rec.name.as_bytes();
        let mut prefix = 0usize;
        let max_prefix = prev_name.len().min(name.len());
        while prefix < max_prefix && prev_name[prefix] == name[prefix] {
            prefix += 1;
        }
        encode_varint(&mut index_raw, prefix as u32);
        encode_varint(&mut index_raw, (name.len() - prefix) as u32);
        index_raw.extend_from_slice(&name[prefix..]);
        prev_name = name;
    }

    // Column 2: cat_set_id.
    for &csid in &rec_cat_sets {
        encode_varint(&mut index_raw, u32::from(csid));
    }

    // Column 3: flags.
    for &flags in &rec_flags {
        encode_varint(&mut index_raw, u32::from(flags));
    }

    // Column 4: zigzag-delta chunk_id.
    let mut prev_cid: i32 = 0;
    for &cid in &chunk_ids {
        let cur = i32::from(cid);
        encode_zigzag(&mut index_raw, cur - prev_cid);
        prev_cid = cur;
    }

    // Column 5: raw_len.
    for rec in records {
        encode_varint(&mut index_raw, rec.raw.len() as u32);
    }

    // Column 6: sparse static_len (only for records with bit 3 set).
    for (rec, &flags) in records.iter().zip(&rec_flags) {
        if (flags & 8) != 0 {
            let slen = rec.still.as_ref().map_or(0, Vec::len);
            encode_varint(&mut index_raw, slen as u32);
        }
    }

    // Optional extra metadata (tags, tone).
    if has_extra_meta {
        for rec in records {
            encode_varint(&mut index_raw, rec.search_tags.len() as u32);
            index_raw.extend_from_slice(rec.search_tags.as_bytes());
        }
        for rec in records {
            encode_varint(&mut index_raw, rec.tone.len() as u32);
            index_raw.extend_from_slice(rec.tone.as_bytes());
        }
    }

    // Optional Kubai layered motion metadata.
    if !motion_lens.is_empty() {
        let mut prev_mcid: i32 = 0;
        for &mcid in &motion_chunk_ids {
            let cur = i32::from(mcid);
            encode_zigzag(&mut index_raw, cur - prev_mcid);
            prev_mcid = cur;
        }
        for &mlen in &motion_lens {
            encode_varint(&mut index_raw, mlen);
        }
    }

    let index_pack = zstd_compress(&index_raw, 19)?;
    fs::write(dir.join("index.pack"), &index_pack).map_err(|e| format!("write index.pack: {e}"))?;

    Ok(PackStats {
        count: records.len(),
        animated_count,
        chunk_count: chunks.len(),
        motion_chunk_count: motion_chunks.len(),
        index_bytes: index_pack.len(),
        payload_bytes,
    })
}

const SEMANTIC_KIND_PUBLISHER: u8 = 0;
const SEMANTIC_KIND_KUBAI_LINE: u8 = 1;
const SEMANTIC_KIND_KUBAI_DUOTONE: u8 = 2;
const SEMANTIC_KIND_KUBAI_LAYERED: u8 = 3;

fn write_semantic_bundle(
    semantic_dir: &Path,
    file_name: &str,
    kind: u8,
    records: &[PackRecord],
    motion_records: Option<&[Vec<u8>]>,
    target_names: &[&str],
) -> Result<usize, String> {
    let by_name: HashMap<&str, usize> = records
        .iter()
        .enumerate()
        .map(|(idx, r)| (r.name.as_str(), idx))
        .collect();
    let mut ordered: Vec<usize> = Vec::with_capacity(target_names.len());
    for &name in target_names {
        let idx = by_name
            .get(name)
            .copied()
            .ok_or_else(|| format!("semantic bundle {file_name} missing icon '{name}'"))?;
        ordered.push(idx);
    }

    let mut buf = Vec::with_capacity(ordered.len() * 256 + 64);
    buf.extend_from_slice(b"NSM2");
    buf.push(kind);
    buf.extend_from_slice(&(ordered.len() as u16).to_le_bytes());

    for &idx in &ordered {
        let rec = &records[idx];
        let mut flags: u8 = 0;
        if rec.animated {
            flags |= 1;
        }
        if rec.loops {
            flags |= 2;
        }
        buf.push(flags);
        encode_varint(&mut buf, rec.raw.len() as u32);
        let aux_len = motion_records
            .map(|m| m[idx].len())
            .unwrap_or_else(|| rec.still.as_ref().map_or(0, Vec::len));
        encode_varint(&mut buf, aux_len as u32);
        encode_varint(&mut buf, rec.tone.len() as u32);
    }
    for &idx in &ordered {
        let rec = &records[idx];
        buf.extend_from_slice(rec.tone.as_bytes());
        buf.extend_from_slice(&rec.raw);
        if let Some(m) = motion_records {
            buf.extend_from_slice(&m[idx]);
        } else if let Some(still) = &rec.still {
            buf.extend_from_slice(still);
        }
    }

    let compressed = zstd_compress(&buf, 19)?;
    fs::write(semantic_dir.join(file_name), &compressed)
        .map_err(|e| format!("write semantic/{file_name}: {e}"))?;
    Ok(compressed.len())
}

pub fn run(_args: &[String]) -> Result<(), String> {
    let t0 = Instant::now();
    let root = repo_root();
    let packs_dir = root.join("website/native/assets/packs");
    let manifest_out = root.join("website/native/src/manifest.bin");

    if packs_dir.exists() {
        fs::remove_dir_all(&packs_dir).map_err(|e| format!("rm {}: {e}", packs_dir.display()))?;
    }
    fs::create_dir_all(&packs_dir).map_err(|e| format!("mkdir {}: {e}", packs_dir.display()))?;

    let mut manifest_collections: Vec<ManifestCollection> = Vec::new();
    let mut global_search_blobs: Vec<Vec<String>> = Vec::new();
    let semantic_dir = packs_dir.join("semantic");
    fs::create_dir_all(&semantic_dir)
        .map_err(|e| format!("mkdir {}: {e}", semantic_dir.display()))?;
    let mut total_files = 0usize;
    let mut total_pack_bytes = 0usize;

    let kubai_prov: Value = serde_json::from_str(
        &fs::read_to_string(root.join("crates/nsh-icons-kubai/data/provenance.json"))
            .map_err(|e| format!("read kubai provenance.json: {e}"))?,
    )
    .map_err(|e| format!("parse kubai provenance.json: {e}"))?;
    let kubai_version = kubai_prov["version"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("crates/nsh-icons-kubai/data/provenance.json missing version")?
        .to_string();

    // 1. Kubai Layered
    {
        let meta = parse_kubai_meta(&root.join("crates/nsh-icons-kubai/src/catalog.rs"), false)?;
        let rest_records = unpack_block_archive(
            &fs::read(root.join("crates/nsh-icons-kubai/data/rest.bin"))
                .map_err(|e| format!("read rest.bin: {e}"))?,
        )?;
        let motion_names = parse_motion_names(
            &fs::read_to_string(root.join("crates/nsh-icons-kubai-motion/src/names.rs"))
                .map_err(|e| format!("read motion names.rs: {e}"))?,
        )?;
        let motion_records = unpack_block_archive(
            &fs::read(root.join("crates/nsh-icons-kubai-motion/data/motion.bin"))
                .map_err(|e| format!("read motion.bin: {e}"))?,
        )?;
        if rest_records.len() != meta.len() {
            return Err(format!(
                "Kubai layered archive count mismatch: meta={}, rest={}",
                meta.len(),
                rest_records.len(),
            ));
        }
        if motion_names.len() != motion_records.len() {
            return Err(format!(
                "Kubai motion archive count mismatch: names={}, records={}",
                motion_names.len(),
                motion_records.len(),
            ));
        }
        let motion_by_name: HashMap<&str, usize> = motion_names
            .iter()
            .enumerate()
            .map(|(idx, name)| (name.as_str(), idx))
            .collect();
        let mut records = Vec::with_capacity(meta.len());
        let mut motions = Vec::with_capacity(meta.len());
        for (i, item) in meta.into_iter().enumerate() {
            let &motion_idx = motion_by_name
                .get(item.name.as_str())
                .ok_or_else(|| format!("Kubai motion archive missing icon {:?}", item.name))?;
            records.push(PackRecord {
                name: item.name,
                categories: item.categories,
                search_tags: item.search_tags,
                tone: item.tone,
                raw: rest_records[i].clone(),
                still: None,
                animated: true,
                loops: false,
            });
            motions.push(motion_records[motion_idx].clone());
        }
        let stats = write_collection_pack(
            &packs_dir,
            "kubai",
            true,
            &records,
            Some(&motions),
            &mut global_search_blobs,
        )?;
        let static_names: Vec<&str> = SemanticIcon::ALL
            .iter()
            .map(|&icon| icon.name_in(IconSet::Kubai))
            .collect();
        total_pack_bytes += write_semantic_bundle(
            &semantic_dir,
            "static-kubai.pack",
            SEMANTIC_KIND_KUBAI_LAYERED,
            &records,
            None,
            &static_names,
        )?;
        total_files += 1;
        let anim_names: Vec<&str> = AnimatedSemanticIcon::ALL
            .iter()
            .map(|&icon| icon.name_in(AnimatedIconSet::Kubai))
            .collect();
        total_pack_bytes += write_semantic_bundle(
            &semantic_dir,
            "anim-kubai.pack",
            SEMANTIC_KIND_KUBAI_LAYERED,
            &records,
            Some(&motions),
            &anim_names,
        )?;
        total_files += 1;
        total_files += 1 + stats.chunk_count + stats.motion_chunk_count;
        total_pack_bytes += stats.index_bytes + stats.payload_bytes;
        manifest_collections.push(ManifestCollection {
            key: "kubai".to_string(),
            kind: "kubai-layered".to_string(),
            name: "Kubai".to_string(),
            crate_name: "nsh-icons-kubai".to_string(),
            count: stats.count,
            animated_count: stats.animated_count,
            opening_icon: "folder".to_string(),
            license: "MIT AND OFL-1.1".to_string(),
            license_key: "kubai".to_string(),
            license_url:
                "https://github.com/kubai087/kubai-icons/blob/master/licenses/LICENSE-ICONS"
                    .to_string(),
            author: "kubai087".to_string(),
            source: "https://github.com/kubai087/kubai-icons".to_string(),
            version: kubai_version.clone(),
            palette: true,
            category: "UI".to_string(),
            tags: vec![
                "animated".to_string(),
                "layered".to_string(),
                "color".to_string(),
                "kubai".to_string(),
            ],
            chunk_count: stats.chunk_count,
            motion_chunk_count: stats.motion_chunk_count,
        });
    }

    // 3. Kubai Duotone
    {
        let meta = parse_kubai_meta(
            &root.join("crates/nsh-icons-kubai/src/duotone_catalog.rs"),
            false,
        )?;
        let ndjson_bytes = zlib_inflate(
            &fs::read(root.join("crates/nsh-icons-kubai/data/duotone.zlib"))
                .map_err(|e| format!("read duotone.zlib: {e}"))?,
        )?;
        let ndjson = String::from_utf8(ndjson_bytes).map_err(|e| e.to_string())?;
        let lines: Vec<&str> = ndjson.split('\n').filter(|l| !l.is_empty()).collect();
        if lines.len() != meta.len() {
            return Err(format!(
                "Duotone count mismatch: {} vs {}",
                lines.len(),
                meta.len()
            ));
        }
        let mut records = Vec::with_capacity(meta.len());
        for (i, item) in meta.into_iter().enumerate() {
            records.push(PackRecord {
                name: item.name,
                categories: item.categories,
                search_tags: item.search_tags,
                tone: item.tone,
                raw: lines[i].as_bytes().to_vec(),
                still: None,
                animated: true,
                loops: false,
            });
        }
        let stats = write_collection_pack(
            &packs_dir,
            "kubai-duotone",
            true,
            &records,
            None,
            &mut global_search_blobs,
        )?;
        let static_names: Vec<&str> = SemanticIcon::ALL
            .iter()
            .map(|&icon| icon.name_in(IconSet::KubaiDuotone))
            .collect();
        total_pack_bytes += write_semantic_bundle(
            &semantic_dir,
            "static-kubai-duotone.pack",
            SEMANTIC_KIND_KUBAI_DUOTONE,
            &records,
            None,
            &static_names,
        )?;
        total_files += 1;
        let anim_names: Vec<&str> = AnimatedSemanticIcon::ALL
            .iter()
            .map(|&icon| icon.name_in(AnimatedIconSet::KubaiDuotone))
            .collect();
        total_pack_bytes += write_semantic_bundle(
            &semantic_dir,
            "anim-kubai-duotone.pack",
            SEMANTIC_KIND_KUBAI_DUOTONE,
            &records,
            None,
            &anim_names,
        )?;
        total_files += 1;
        total_files += 1 + stats.chunk_count;
        total_pack_bytes += stats.index_bytes + stats.payload_bytes;
        manifest_collections.push(ManifestCollection {
            key: "kubai-duotone".to_string(),
            kind: "kubai-duotone".to_string(),
            name: "Kubai Duotone".to_string(),
            crate_name: "nsh-icons-kubai".to_string(),
            count: stats.count,
            animated_count: stats.animated_count,
            opening_icon: "folder".to_string(),
            license: "MIT AND OFL-1.1".to_string(),
            license_key: "kubai".to_string(),
            license_url:
                "https://github.com/kubai087/kubai-icons/blob/master/licenses/LICENSE-ICONS"
                    .to_string(),
            author: "kubai087".to_string(),
            source: "https://github.com/kubai087/kubai-icons".to_string(),
            version: kubai_version.clone(),
            palette: true,
            category: "UI".to_string(),
            tags: vec![
                "animated".to_string(),
                "duotone".to_string(),
                "solid".to_string(),
                "kubai".to_string(),
            ],
            chunk_count: stats.chunk_count,
            motion_chunk_count: 0,
        });
    }

    // 4. Kubai Line
    {
        let meta = parse_kubai_meta(
            &root.join("crates/nsh-icons-kubai/src/line_catalog.rs"),
            true,
        )?;
        let ndjson_bytes = zlib_inflate(
            &fs::read(root.join("crates/nsh-icons-kubai/data/line.zlib"))
                .map_err(|e| format!("read line.zlib: {e}"))?,
        )?;
        let ndjson = String::from_utf8(ndjson_bytes).map_err(|e| e.to_string())?;
        let lines: Vec<&str> = ndjson.split('\n').filter(|l| !l.is_empty()).collect();
        if lines.len() != meta.len() {
            return Err(format!(
                "Line count mismatch: {} vs {}",
                lines.len(),
                meta.len()
            ));
        }
        let mut records = Vec::with_capacity(meta.len());
        for (i, item) in meta.into_iter().enumerate() {
            records.push(PackRecord {
                name: item.name,
                categories: item.categories,
                search_tags: item.search_tags,
                tone: item.tone,
                raw: lines[i].as_bytes().to_vec(),
                still: None,
                animated: true,
                loops: item.loops,
            });
        }
        let stats = write_collection_pack(
            &packs_dir,
            "kubai-line",
            true,
            &records,
            None,
            &mut global_search_blobs,
        )?;
        let static_names: Vec<&str> = SemanticIcon::ALL
            .iter()
            .map(|&icon| icon.name_in(IconSet::KubaiLine))
            .collect();
        total_pack_bytes += write_semantic_bundle(
            &semantic_dir,
            "static-kubai-line.pack",
            SEMANTIC_KIND_KUBAI_LINE,
            &records,
            None,
            &static_names,
        )?;
        total_files += 1;
        let anim_names: Vec<&str> = AnimatedSemanticIcon::ALL
            .iter()
            .map(|&icon| icon.name_in(AnimatedIconSet::KubaiLine))
            .collect();
        total_pack_bytes += write_semantic_bundle(
            &semantic_dir,
            "anim-kubai-line.pack",
            SEMANTIC_KIND_KUBAI_LINE,
            &records,
            None,
            &anim_names,
        )?;
        total_files += 1;
        total_files += 1 + stats.chunk_count;
        total_pack_bytes += stats.index_bytes + stats.payload_bytes;
        manifest_collections.push(ManifestCollection {
            key: "kubai-line".to_string(),
            kind: "kubai-line".to_string(),
            name: "Kubai Line".to_string(),
            crate_name: "nsh-icons-kubai".to_string(),
            count: stats.count,
            animated_count: stats.animated_count,
            opening_icon: "folder".to_string(),
            license: "MIT AND OFL-1.1".to_string(),
            license_key: "kubai".to_string(),
            license_url:
                "https://github.com/kubai087/kubai-icons/blob/master/licenses/LICENSE-ICONS"
                    .to_string(),
            author: "kubai087".to_string(),
            source: "https://github.com/kubai087/kubai-icons".to_string(),
            version: kubai_version,
            palette: false,
            category: "UI".to_string(),
            tags: vec![
                "animated".to_string(),
                "line".to_string(),
                "stroke".to_string(),
                "kubai".to_string(),
            ],
            chunk_count: stats.chunk_count,
            motion_chunk_count: 0,
        });
    }

    // 5. All publisher collections from generated/manifest.json
    let gen_manifest: Value = serde_json::from_str(
        &fs::read_to_string(root.join("tools/collections/generated/manifest.json"))
            .map_err(|e| format!("read manifest.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let sources_json: Value = serde_json::from_str(
        &fs::read_to_string(root.join("collections/sources.json"))
            .map_err(|e| format!("read sources.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;
    let policy_json: Value = serde_json::from_str(
        &fs::read_to_string(root.join("collections/policy.json"))
            .map_err(|e| format!("read policy.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;

    let mut pkgs_by_prefix: HashMap<String, Vec<&Value>> = HashMap::new();
    for pkg in gen_manifest["packages"]
        .as_array()
        .ok_or("manifest.json missing packages")?
    {
        if pkg.get("kind").and_then(Value::as_str) == Some("merged") {
            continue;
        }
        let prefix = pkg["prefix"]
            .as_str()
            .ok_or("package missing prefix")?
            .to_string();
        pkgs_by_prefix.entry(prefix).or_default().push(pkg);
    }

    for col in gen_manifest["collections"]
        .as_array()
        .ok_or("manifest.json missing collections")?
    {
        let prefix = col["prefix"].as_str().ok_or("collection missing prefix")?;
        let mut parts = pkgs_by_prefix.get(prefix).cloned().unwrap_or_default();
        parts.sort_by_key(|p| p.get("part").and_then(Value::as_u64).unwrap_or(0));
        if parts.is_empty() {
            return Err(format!("Missing packages for publisher prefix {prefix}"));
        }

        let mut records: Vec<PackRecord> = Vec::new();
        for part in parts {
            let pkg_name = part["package"].as_str().ok_or("part missing package")?;
            let dir = match part.get("directory").and_then(Value::as_str) {
                Some(d) => root.join(d),
                None => root.join("crates").join(pkg_name),
            };
            let data_dir = match part.get("dataDirectory").and_then(Value::as_str) {
                Some(d) => root.join(d),
                None => dir.join("data"),
            };
            let cat_sets = parse_publisher_category_sets(&dir.join("src/lib.rs"))?;
            let idx_buf = fs::read(data_dir.join("index.bin"))
                .map_err(|e| format!("read {}/index.bin: {e}", data_dir.display()))?;
            let names_buf = fs::read(data_dir.join("names.bin"))
                .map_err(|e| format!("read {}/names.bin: {e}", data_dir.display()))?;
            let pay_buf = fs::read(data_dir.join("payload.bin"))
                .map_err(|e| format!("read {}/payload.bin: {e}", data_dir.display()))?;
            let count = idx_buf.len() / 24;
            for i in 0..count {
                let base = i * 24;
                let name_off =
                    u32::from_le_bytes(idx_buf[base..base + 4].try_into().unwrap()) as usize;
                let name_len =
                    u16::from_le_bytes(idx_buf[base + 4..base + 6].try_into().unwrap()) as usize;
                let cat_set_id =
                    u16::from_le_bytes(idx_buf[base + 6..base + 8].try_into().unwrap()) as usize;
                let raw_off =
                    u32::from_le_bytes(idx_buf[base + 8..base + 12].try_into().unwrap()) as usize;
                let raw_len =
                    u32::from_le_bytes(idx_buf[base + 12..base + 16].try_into().unwrap()) as usize;
                let static_off =
                    u32::from_le_bytes(idx_buf[base + 16..base + 20].try_into().unwrap()) as usize;
                let static_len =
                    u32::from_le_bytes(idx_buf[base + 20..base + 24].try_into().unwrap()) as usize;
                let name = std::str::from_utf8(&names_buf[name_off..name_off + name_len])
                    .map_err(|e| format!("{prefix}: invalid UTF-8 icon name: {e}"))?
                    .to_string();
                let raw_compressed = &pay_buf[raw_off..raw_off + raw_len];
                let raw = zlib_inflate(raw_compressed).unwrap_or_else(|_| raw_compressed.to_vec());
                let still = if static_len > 0 && !(static_off == raw_off && static_len == raw_len) {
                    let s_compressed = &pay_buf[static_off..static_off + static_len];
                    Some(zlib_inflate(s_compressed).unwrap_or_else(|_| s_compressed.to_vec()))
                } else {
                    None
                };
                records.push(PackRecord {
                    name,
                    categories: cat_sets.get(cat_set_id).cloned().unwrap_or_default(),
                    search_tags: String::new(),
                    tone: String::new(),
                    raw,
                    still,
                    animated: static_len > 0,
                    loops: false,
                });
            }
        }

        let stats = write_collection_pack(
            &packs_dir,
            prefix,
            prefix == "lucide",
            &records,
            None,
            &mut global_search_blobs,
        )?;
        if let Some(set) = IconSet::from_prefix(prefix) {
            let names: Vec<&str> = SemanticIcon::ALL
                .iter()
                .map(|&icon| icon.name_in(set))
                .collect();
            total_pack_bytes += write_semantic_bundle(
                &semantic_dir,
                &format!("static-{prefix}.pack"),
                SEMANTIC_KIND_PUBLISHER,
                &records,
                None,
                &names,
            )?;
            total_files += 1;
        }
        if let Some(anim_set) = AnimatedIconSet::from_prefix(prefix) {
            let names: Vec<&str> = AnimatedSemanticIcon::ALL
                .iter()
                .map(|&icon| icon.name_in(anim_set))
                .collect();
            total_pack_bytes += write_semantic_bundle(
                &semantic_dir,
                &format!("anim-{prefix}.pack"),
                SEMANTIC_KIND_PUBLISHER,
                &records,
                None,
                &names,
            )?;
            total_files += 1;
        }
        total_files += 1 + stats.chunk_count;
        total_pack_bytes += stats.index_bytes + stats.payload_bytes;

        let src_info = &sources_json["collections"][prefix]["info"];
        let pol = &policy_json["collections"][prefix];
        let tags = src_info
            .get("tags")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        manifest_collections.push(ManifestCollection {
            key: prefix.to_string(),
            kind: "publisher".to_string(),
            name: col["name"].as_str().unwrap_or(prefix).to_string(),
            crate_name: format!("nsh-icons-{prefix}"),
            count: stats.count,
            animated_count: stats.animated_count,
            opening_icon: if prefix == "lucide" && records.iter().any(|r| r.name == "folder") {
                "folder".to_string()
            } else {
                records.first().map(|r| r.name.clone()).unwrap_or_default()
            },
            license: pol["license"].as_str().unwrap_or("").to_string(),
            license_key: prefix.to_string(),
            license_url: pol["license_url"].as_str().unwrap_or("").to_string(),
            author: pol["author"].as_str().unwrap_or("").to_string(),
            source: pol["source"].as_str().unwrap_or("").to_string(),
            version: src_info
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            palette: src_info
                .get("palette")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            category: src_info
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            tags,
            chunk_count: stats.chunk_count,
            motion_chunk_count: 0,
        });
    }

    // 6. On-demand license documents
    let lic_dir = packs_dir.join("licenses");
    fs::create_dir_all(&lic_dir).map_err(|e| format!("mkdir {}: {e}", lic_dir.display()))?;
    let mut write_license_pack =
        |key: &str, obligations: &[String], text: &str| -> Result<(), String> {
            let json = serde_json::to_vec(&LicensePackDocument { obligations, text })
                .map_err(|e| e.to_string())?;
            let payload = zstd_compress(&json, 19)?;
            fs::write(lic_dir.join(format!("{key}.bin")), &payload)
                .map_err(|e| format!("write license pack {key}.bin: {e}"))?;
            total_files += 1;
            total_pack_bytes += payload.len();
            Ok(())
        };

    let (kubai_obligations, kubai_lic_text) = build_kubai_license_bundle(&root)?;
    write_license_pack("kubai", &kubai_obligations, &kubai_lic_text)?;

    if let Some(map) = policy_json["collections"].as_object() {
        for (prefix, entry) in map {
            if entry.get("status").and_then(Value::as_str) != Some("include") {
                continue;
            }
            let lic_file = entry["license_file"]
                .as_str()
                .ok_or_else(|| format!("{prefix}: missing license_file"))?;
            let text = fs::read_to_string(root.join(lic_file))
                .map_err(|e| format!("read {lic_file}: {e}"))?;
            let obligations: Vec<String> = entry
                .get("obligations")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            write_license_pack(prefix, &obligations, &text)?;
        }
    }

    // Sort manifest and global search blobs together by display name for a single unified catalog.
    {
        if global_search_blobs.len() != manifest_collections.len() {
            return Err(format!(
                "Global search blob count mismatch: {} vs {}",
                global_search_blobs.len(),
                manifest_collections.len()
            ));
        }
        let mut combined: Vec<(ManifestCollection, Vec<String>)> = manifest_collections
            .into_iter()
            .zip(global_search_blobs)
            .collect();
        combined.sort_by(|(a, _), (b, _)| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.key.cmp(&b.key))
        });
        let (sorted_cols, sorted_blobs): (Vec<_>, Vec<_>) = combined.into_iter().unzip();
        manifest_collections = sorted_cols;
        global_search_blobs = sorted_blobs;
    }

    // 7. Front-coded global search pack v2 (NGS2, Zstd level 19)
    {
        let count = global_search_blobs.len();
        let mut raw = Vec::with_capacity(4 + count * 32);
        raw.extend_from_slice(b"NGS2");
        raw.extend_from_slice(&(count as u32).to_le_bytes());
        for lines in &global_search_blobs {
            encode_varint(&mut raw, lines.len() as u32);
            let mut prev: &[u8] = &[];
            for line in lines {
                let bytes = line.as_bytes();
                let mut prefix = 0usize;
                let max_prefix = prev.len().min(bytes.len());
                while prefix < max_prefix && prev[prefix] == bytes[prefix] {
                    prefix += 1;
                }
                encode_varint(&mut raw, prefix as u32);
                encode_varint(&mut raw, (bytes.len() - prefix) as u32);
                raw.extend_from_slice(&bytes[prefix..]);
                prev = bytes;
            }
        }
        let global_pack = zstd_compress(&raw, 19)?;
        fs::write(packs_dir.join("global-search.pack"), &global_pack)
            .map_err(|e| format!("write global-search.pack: {e}"))?;
        total_files += 1;
        total_pack_bytes += global_pack.len();
    }

    // 8. Embedded manifest.bin (Zstd level 19)
    let manifest_json = serde_json::to_vec(&ManifestDocument {
        collections: manifest_collections,
    })
    .map_err(|e| e.to_string())?;
    let manifest_bin = zstd_compress(&manifest_json, 19)?;
    fs::write(&manifest_out, &manifest_bin)
        .map_err(|e| format!("write {}: {e}", manifest_out.display()))?;

    let decoded: Value = serde_json::from_slice(&manifest_json).unwrap();
    let cols = decoded["collections"].as_array().unwrap();
    let total_icons: u64 = cols.iter().filter_map(|c| c["count"].as_u64()).sum();
    let total_animated: u64 = cols
        .iter()
        .filter_map(|c| c["animatedCount"].as_u64())
        .sum();
    let animated_sets = cols
        .iter()
        .filter(|c| c["animatedCount"].as_u64().unwrap_or(0) > 0)
        .count();

    println!(
        "Built {} collections ({total_icons} icons, {total_animated} animated across {animated_sets} sets) into {total_files} pack files ({:.2} MB); manifest.bin = {:.1} KB in {:.2}s",
        cols.len(),
        total_pack_bytes as f64 / 1024.0 / 1024.0,
        manifest_bin.len() as f64 / 1024.0,
        t0.elapsed().as_secs_f64()
    );

    Ok(())
}

fn build_kubai_license_bundle(root: &Path) -> Result<(Vec<String>, String), String> {
    let icons_mit = fs::read_to_string(root.join("crates/nsh-icons-kubai/LICENSE-ICONS"))
        .map_err(|e| format!("read kubai LICENSE-ICONS: {e}"))?;
    let engine_lic = fs::read_to_string(root.join("crates/nsh-icons-kubai/LICENSE-ENGINE"))
        .map_err(|e| format!("read kubai LICENSE-ENGINE: {e}"))?;
    let notice = fs::read_to_string(root.join("crates/nsh-icons-kubai/NOTICE"))
        .map_err(|e| format!("read kubai NOTICE: {e}"))?;
    let jb_ofl = fs::read_to_string(root.join("crates/nsh-icons-kubai/LICENSE-JETBRAINS-MONO"))
        .map_err(|e| format!("read kubai LICENSE-JETBRAINS-MONO: {e}"))?;
    let noto_ofl = fs::read_to_string(root.join("crates/nsh-icons-kubai/LICENSE-NOTO"))
        .map_err(|e| format!("read kubai LICENSE-NOTO: {e}"))?;
    let obligations = vec![
        "Wrapper code, Kubai SVG icon artwork, and the derived palette algorithm are licensed under MIT (LICENSE / LICENSE-ICONS)."
            .to_string(),
        "The Kubai Style Engine (0.2.0) for continuous Round-to-Sharp restyling of Kubai Line icons is integrated with author permission under LICENSE-ENGINE; restyled icons may be freely used in apps, websites, and product design systems."
            .to_string(),
        "Embedded glyph paths for text-bearing icons are derived from JetBrains Mono and Noto Sans CJK under SIL OFL 1.1."
            .to_string(),
        "Retain the MIT copyright notices, Kubai Style Engine notice, and SIL OFL 1.1 license texts when redistributing; do not sell the underlying font software by itself."
            .to_string(),
    ];
    let text = format!(
        "=== Attribution & Authorization Notice (NOTICE) ===\n\n{}\n\n\
         === Kubai Icons & Palette Algorithm (MIT — LICENSE-ICONS) ===\n\n{}\n\n\
         === Kubai Style Engine (Authorized — LICENSE-ENGINE) ===\n\n{}\n\n\
         === JetBrains Mono Glyph Paths (SIL OFL 1.1 — LICENSE-JETBRAINS-MONO) ===\n\n{}\n\n\
         === Noto Sans CJK Glyph Paths (SIL OFL 1.1 — LICENSE-NOTO) ===\n\n{}\n",
        notice.trim(),
        icons_mit.trim(),
        engine_lic.trim(),
        jb_ofl.trim(),
        noto_ofl.trim(),
    );
    Ok((obligations, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kubai_license_bundle_accurately_separates_mit_artwork_and_ofl_font_glyphs() {
        let root = repo_root();
        let (obligations, text) = build_kubai_license_bundle(&root).unwrap();
        assert!(
            obligations
                .iter()
                .any(|o| o.contains("Kubai SVG icon artwork") && o.contains("MIT")),
            "obligations must attribute Kubai SVG artwork to MIT: {obligations:?}"
        );
        assert!(
            obligations
                .iter()
                .any(|o| o.contains("JetBrains Mono") && o.contains("SIL OFL 1.1")),
            "obligations must attribute font glyph paths to SIL OFL 1.1: {obligations:?}"
        );
        assert!(text.contains("MIT License"));
        assert!(text.contains("LICENSE-JETBRAINS-MONO"));
        assert!(text.contains("LICENSE-NOTO"));
        assert!(text.contains("SIL OPEN FONT LICENSE"));
    }

    #[test]
    fn global_search_line_preserves_repeated_words_in_compound_phrases() {
        let rec = PackRecord {
            name: "fold-horizontal".to_string(),
            categories: vec!["arrows".to_string()],
            search_tags: "左右折叠 arrow right and line vertical and arrow left".to_string(),
            tone: String::new(),
            raw: Vec::new(),
            still: None,
            animated: true,
            loops: false,
        };
        let line = build_global_search_line(&rec);
        assert!(line.starts_with('\x01'));
        assert!(
            line.contains("arrow right"),
            "missing 'arrow right' in {line}"
        );
        assert!(
            line.contains("arrow left"),
            "missing 'arrow left' in {line}"
        );
    }
}
