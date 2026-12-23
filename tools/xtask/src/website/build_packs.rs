use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::kubai::motion_codec::unpack_block_archive;
use crate::util::{repo_root, zlib_deflate_best, zlib_inflate};

const CHUNK_LIMIT: usize = 512 * 1024;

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
    let src = fs::read_to_string(file_path)
        .map_err(|e| format!("read {}: {e}", file_path.display()))?;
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
            re_loops
                .captures(body)
                .is_some_and(|c| &c[1] == "true")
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
    records: &[PackRecord],
    motion_records: Option<&[Vec<u8>]>,
    global_search_blobs: &mut Vec<Vec<u8>>,
) -> Result<PackStats, String> {
    let search_blob = records
        .iter()
        .map(build_global_search_line)
        .collect::<Vec<_>>()
        .join("\n")
        .into_bytes();
    global_search_blobs.push(search_blob);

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

    let mut str_buf: Vec<u8> = Vec::new();
    let mut intern_str = |s: &str| -> (u32, u16) {
        if s.is_empty() {
            return (0, 0);
        }
        let off = str_buf.len() as u32;
        str_buf.extend_from_slice(s.as_bytes());
        (off, s.len() as u16)
    };

    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut cur_chunk: Vec<u8> = Vec::new();

    struct PackedRec {
        name_off: u32,
        name_len: u16,
        cat_set_id: u16,
        flags: u16,
        chunk_id: u16,
        raw_off: u32,
        raw_len: u32,
        static_off: u32,
        static_len: u32,
        tags_off: u32,
        tags_len: u16,
        tone_off: u32,
        tone_len: u16,
    }

    let mut packed_records: Vec<PackedRec> = Vec::with_capacity(records.len());
    let mut has_extra_meta = false;
    let mut animated_count = 0usize;

    for rec in records {
        let still_len = rec.still.as_ref().map_or(0, Vec::len);
        let need = rec.raw.len() + still_len;
        if !cur_chunk.is_empty() && cur_chunk.len() + need > CHUNK_LIMIT {
            chunks.push(std::mem::take(&mut cur_chunk));
        }
        let chunk_id = chunks.len() as u16;
        let raw_off = cur_chunk.len() as u32;
        cur_chunk.extend_from_slice(&rec.raw);

        let (static_off, static_len) = match &rec.still {
            Some(still) if !still.is_empty() => {
                let off = cur_chunk.len() as u32;
                cur_chunk.extend_from_slice(still);
                (off, still.len() as u32)
            }
            _ => (0, 0),
        };

        let (name_off, name_len) = intern_str(&rec.name);
        let (tags_off, tags_len) = intern_str(&rec.search_tags);
        let (tone_off, tone_len) = intern_str(&rec.tone);
        if tags_len > 0 || tone_len > 0 {
            has_extra_meta = true;
        }

        let cat_set_id = intern_cat_set(&rec.categories);
        let mut flags: u16 = 0;
        if rec.animated {
            flags |= 1;
            animated_count += 1;
        }
        if rec.loops {
            flags |= 2;
        }
        if tone_len > 0 {
            flags |= 4;
        }

        packed_records.push(PackedRec {
            name_off,
            name_len,
            cat_set_id,
            flags,
            chunk_id,
            raw_off,
            raw_len: rec.raw.len() as u32,
            static_off,
            static_len,
            tags_off,
            tags_len,
            tone_off,
            tone_len,
        });
    }
    if !cur_chunk.is_empty() {
        chunks.push(cur_chunk);
    }

    for (i, chunk) in chunks.iter().enumerate() {
        fs::write(dir.join(format!("chunk-{i:03}.bin")), chunk)
            .map_err(|e| format!("write chunk-{i:03}.bin: {e}"))?;
    }

    let mut motion_chunks: Vec<Vec<u8>> = Vec::new();
    let mut motion_meta: Vec<(u16, u32, u32)> = Vec::new();
    if let Some(mrecs) = motion_records
        && !mrecs.is_empty()
    {
        let mut cur_m: Vec<u8> = Vec::new();
        for buf in mrecs {
            if !cur_m.is_empty() && cur_m.len() + buf.len() > CHUNK_LIMIT {
                motion_chunks.push(std::mem::take(&mut cur_m));
            }
            motion_meta.push((motion_chunks.len() as u16, cur_m.len() as u32, buf.len() as u32));
            cur_m.extend_from_slice(buf);
        }
        if !cur_m.is_empty() {
            motion_chunks.push(cur_m);
        }
        for (i, mchunk) in motion_chunks.iter().enumerate() {
            fs::write(dir.join(format!("motion-{i:03}.bin")), mchunk)
                .map_err(|e| format!("write motion-{i:03}.bin: {e}"))?;
        }
    }

    let mut cat_table = Vec::with_capacity(categories.len() * 6);
    for cat in &categories {
        let (off, len) = intern_str(cat);
        cat_table.extend_from_slice(&off.to_le_bytes());
        cat_table.extend_from_slice(&len.to_le_bytes());
    }

    let mut cat_set_buf = Vec::new();
    for ids in &cat_sets {
        cat_set_buf.extend_from_slice(&(ids.len() as u16).to_le_bytes());
        for &id in ids {
            cat_set_buf.extend_from_slice(&id.to_le_bytes());
        }
    }

    let mut rec_buf = Vec::with_capacity(packed_records.len() * 28);
    for r in &packed_records {
        rec_buf.extend_from_slice(&r.name_off.to_le_bytes());
        rec_buf.extend_from_slice(&r.name_len.to_le_bytes());
        rec_buf.extend_from_slice(&r.cat_set_id.to_le_bytes());
        rec_buf.extend_from_slice(&r.flags.to_le_bytes());
        rec_buf.extend_from_slice(&r.chunk_id.to_le_bytes());
        rec_buf.extend_from_slice(&r.raw_off.to_le_bytes());
        rec_buf.extend_from_slice(&r.raw_len.to_le_bytes());
        rec_buf.extend_from_slice(&r.static_off.to_le_bytes());
        rec_buf.extend_from_slice(&r.static_len.to_le_bytes());
    }

    let mut extra_buf = Vec::with_capacity(if has_extra_meta {
        packed_records.len() * 12
    } else {
        0
    });
    if has_extra_meta {
        for r in &packed_records {
            extra_buf.extend_from_slice(&r.tags_off.to_le_bytes());
            extra_buf.extend_from_slice(&r.tags_len.to_le_bytes());
            extra_buf.extend_from_slice(&r.tone_off.to_le_bytes());
            extra_buf.extend_from_slice(&r.tone_len.to_le_bytes());
        }
    }

    let mut motion_buf = Vec::with_capacity(motion_meta.len() * 10);
    for &(chunk_id, off, len) in &motion_meta {
        motion_buf.extend_from_slice(&chunk_id.to_le_bytes());
        motion_buf.extend_from_slice(&off.to_le_bytes());
        motion_buf.extend_from_slice(&len.to_le_bytes());
    }

    let mut index_raw = Vec::with_capacity(
        28 + cat_table.len()
            + cat_set_buf.len()
            + rec_buf.len()
            + extra_buf.len()
            + motion_buf.len()
            + str_buf.len(),
    );
    index_raw.extend_from_slice(&(packed_records.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&(categories.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&(cat_sets.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&(if has_extra_meta { 1u32 } else { 0u32 }).to_le_bytes());
    index_raw.extend_from_slice(&(motion_meta.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&(str_buf.len() as u32).to_le_bytes());
    index_raw.extend_from_slice(&0u32.to_le_bytes());
    index_raw.extend_from_slice(&cat_table);
    index_raw.extend_from_slice(&cat_set_buf);
    index_raw.extend_from_slice(&rec_buf);
    index_raw.extend_from_slice(&extra_buf);
    index_raw.extend_from_slice(&motion_buf);
    index_raw.extend_from_slice(&str_buf);

    let index_pack = zlib_deflate_best(&index_raw)?;
    fs::write(dir.join("index.pack"), &index_pack)
        .map_err(|e| format!("write index.pack: {e}"))?;

    let payload_bytes: usize = chunks.iter().map(Vec::len).sum::<usize>()
        + motion_chunks.iter().map(Vec::len).sum::<usize>();

    Ok(PackStats {
        count: packed_records.len(),
        animated_count,
        chunk_count: chunks.len(),
        motion_chunk_count: motion_chunks.len(),
        index_bytes: index_pack.len(),
        payload_bytes,
    })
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
    let mut global_search_blobs: Vec<Vec<u8>> = Vec::new();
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
        let motion_records = unpack_block_archive(
            &fs::read(root.join("crates/nsh-icons-kubai-motion/data/motion.bin"))
                .map_err(|e| format!("read motion.bin: {e}"))?,
        )?;
        if rest_records.len() != meta.len() || motion_records.len() != meta.len() {
            return Err(format!(
                "Kubai layered archive count mismatch: meta={}, rest={}, motion={}",
                meta.len(),
                rest_records.len(),
                motion_records.len()
            ));
        }
        let mut records = Vec::with_capacity(meta.len());
        let mut motions = Vec::with_capacity(meta.len());
        for (i, item) in meta.into_iter().enumerate() {
            records.push(PackRecord {
                name: item.name,
                categories: item.categories,
                search_tags: item.search_tags,
                tone: item.tone,
                raw: zlib_deflate_best(&rest_records[i])?,
                still: None,
                animated: true,
                loops: false,
            });
            motions.push(zlib_deflate_best(&motion_records[i])?);
        }
        let stats = write_collection_pack(
            &packs_dir,
            "kubai",
            &records,
            Some(&motions),
            &mut global_search_blobs,
        )?;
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
            license_url: "https://github.com/kubai087/kubai-icons/blob/master/licenses/LICENSE-ICONS"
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
                raw: zlib_deflate_best(lines[i].as_bytes())?,
                still: None,
                animated: true,
                loops: false,
            });
        }
        let stats = write_collection_pack(
            &packs_dir,
            "kubai-duotone",
            &records,
            None,
            &mut global_search_blobs,
        )?;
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
            license_url: "https://github.com/kubai087/kubai-icons/blob/master/licenses/LICENSE-ICONS"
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
        let meta =
            parse_kubai_meta(&root.join("crates/nsh-icons-kubai/src/line_catalog.rs"), true)?;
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
                raw: zlib_deflate_best(lines[i].as_bytes())?,
                still: None,
                animated: true,
                loops: item.loops,
            });
        }
        let stats = write_collection_pack(
            &packs_dir,
            "kubai-line",
            &records,
            None,
            &mut global_search_blobs,
        )?;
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
            license_url: "https://github.com/kubai087/kubai-icons/blob/master/licenses/LICENSE-ICONS"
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
                let raw = pay_buf[raw_off..raw_off + raw_len].to_vec();
                let still = if static_len > 0 && !(static_off == raw_off && static_len == raw_len) {
                    Some(pay_buf[static_off..static_off + static_len].to_vec())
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
            &records,
            None,
            &mut global_search_blobs,
        )?;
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
    let mut write_license_pack = |key: &str, obligations: &[String], text: &str| -> Result<(), String> {
        let json = serde_json::to_vec(&LicensePackDocument { obligations, text })
            .map_err(|e| e.to_string())?;
        let payload = zlib_deflate_best(&json)?;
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
        let mut combined: Vec<(ManifestCollection, Vec<u8>)> = manifest_collections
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

    // 7. Global search pack
    {
        let count = global_search_blobs.len();
        let mut raw = Vec::with_capacity(
            4 + count * 8 + global_search_blobs.iter().map(Vec::len).sum::<usize>(),
        );
        raw.extend_from_slice(&(count as u32).to_le_bytes());
        let mut offset: u32 = 0;
        for blob in &global_search_blobs {
            let len = blob.len() as u32;
            raw.extend_from_slice(&offset.to_le_bytes());
            raw.extend_from_slice(&len.to_le_bytes());
            offset += len;
        }
        for blob in &global_search_blobs {
            raw.extend_from_slice(blob);
        }
        let global_pack = zlib_deflate_best(&raw)?;
        fs::write(packs_dir.join("global-search.pack"), &global_pack)
            .map_err(|e| format!("write global-search.pack: {e}"))?;
        total_files += 1;
        total_pack_bytes += global_pack.len();
    }

    // 8. Embedded manifest.bin
    let manifest_json = serde_json::to_vec(&ManifestDocument {
        collections: manifest_collections,
    })
    .map_err(|e| e.to_string())?;
    let manifest_bin = zlib_deflate_best(&manifest_json)?;
    fs::write(&manifest_out, &manifest_bin)
        .map_err(|e| format!("write {}: {e}", manifest_out.display()))?;

    let decoded: Value = serde_json::from_slice(&manifest_json).unwrap();
    let cols = decoded["collections"].as_array().unwrap();
    let total_icons: u64 = cols.iter().filter_map(|c| c["count"].as_u64()).sum();
    let total_animated: u64 = cols.iter().filter_map(|c| c["animatedCount"].as_u64()).sum();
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
        assert!(line.contains("arrow right"), "missing 'arrow right' in {line}");
        assert!(line.contains("arrow left"), "missing 'arrow left' in {line}");
    }
}
