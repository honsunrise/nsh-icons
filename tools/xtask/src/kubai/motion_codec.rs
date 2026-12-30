//! Lossless binary codecs for Kubai Layered rest & motion payloads:
//! - `KM01`: Multi-skeleton + 2nd-order fixed-point delta varint encoding.
//! - `KB01`: Block-packed zlib archive (default 32 records/block).

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use regex::Regex;

use crate::util::{zlib_deflate_best, zlib_inflate};

const KM01_MAGIC: &[u8; 4] = b"KM01";
const KB01_MAGIC: &[u8; 4] = b"KB01";
pub const DEFAULT_BLOCK_SIZE: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MotionPayload {
    Linear(Vec<String>),
    Phased { f: Vec<String>, r: Vec<String> },
}

fn num_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"-?(?:\d+\.\d+|\d+)").unwrap())
}

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push(((v & 0x7f) as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn decode_varint(buf: &[u8], off: &mut usize) -> Result<u64, String> {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    while *off < buf.len() {
        let byte = buf[*off];
        *off += 1;
        result |= ((byte & 0x7f) as u64) << shift;
        if (byte & 0x80) == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift > 63 {
            return Err("KM01 varint overflow".to_string());
        }
    }
    Err("KM01 truncated varint".to_string())
}

fn zigzag_encode(n: i128) -> Result<u64, String> {
    let u = if n >= 0 {
        (n as u128) << 1
    } else {
        (((-n) as u128) << 1) - 1
    };
    u64::try_from(u).map_err(|_| format!("KM01 zigzag overflow for {n}"))
}

fn zigzag_decode(u: u64) -> i128 {
    let u = u as u128;
    if (u & 1) == 0 {
        (u >> 1) as i128
    } else {
        -(((u >> 1) + 1) as i128)
    }
}

fn split_numbers(s: &str) -> (Vec<String>, Vec<String>) {
    let mut parts = Vec::new();
    let mut nums = Vec::new();
    let mut last = 0;
    for m in num_regex().find_iter(s) {
        parts.push(s[last..m.start()].to_string());
        nums.push(m.as_str().to_string());
        last = m.end();
    }
    parts.push(s[last..].to_string());
    (parts, nums)
}

fn format_scaled(value: i128, scale: i128, dp: u8, trim: bool) -> String {
    if dp == 0 {
        return value.to_string();
    }
    let neg = value < 0;
    let abs = value.unsigned_abs();
    let scale_u = scale as u128;
    let int_part = abs / scale_u;
    let frac_part = format!("{:0width$}", abs % scale_u, width = dp as usize);
    let mut out = format!("{}{}.{}", if neg { "-" } else { "" }, int_part, frac_part);
    if trim {
        while out.ends_with('0') {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
    out
}

fn try_encode_numeric_slot(values: &[String]) -> Option<Vec<u8>> {
    let mut max_dp: usize = 0;
    for s in values {
        if s == "-0" || (s.starts_with("-0.") && s[3..].bytes().all(|b| b == b'0')) {
            return None;
        }
        if let Some(dot) = s.find('.') {
            let ip = &s[..dot];
            let fp = &s[dot + 1..];
            if fp.len() > 4 {
                return None;
            }
            if (ip.len() > 1 && ip.starts_with('0')) || (ip.len() > 2 && ip.starts_with("-0")) {
                return None;
            }
            if fp.len() > max_dp {
                max_dp = fp.len();
            }
        } else if (s.len() > 1 && s.starts_with('0')) || (s.len() > 2 && s.starts_with("-0")) {
            return None;
        }
    }

    let dp = max_dp as u8;
    let scale: i128 = 10_i128.pow(dp as u32);
    let limit: i128 = 1_i128 << 60;
    let mut ints = Vec::with_capacity(values.len());

    for s in values {
        let neg = s.starts_with('-');
        let body = if neg { &s[1..] } else { s.as_str() };
        let mut v = if let Some(dot) = body.find('.') {
            let ip: i128 = body[..dot].parse().ok()?;
            let mut fp_str = body[dot + 1..].to_string();
            while fp_str.len() < max_dp {
                fp_str.push('0');
            }
            let fp: i128 = if fp_str.is_empty() {
                0
            } else {
                fp_str.parse().ok()?
            };
            ip.checked_mul(scale)?.checked_add(fp)?
        } else {
            let ip: i128 = body.parse().ok()?;
            ip.checked_mul(scale)?
        };
        if neg {
            v = -v;
        }
        if v < -limit || v > limit {
            return None;
        }
        ints.push(v);
    }

    let mode: u8 = if ints
        .iter()
        .enumerate()
        .all(|(i, &v)| format_scaled(v, scale, dp, false) == values[i])
    {
        0
    } else if ints
        .iter()
        .enumerate()
        .all(|(i, &v)| format_scaled(v, scale, dp, true) == values[i])
    {
        1
    } else {
        return None;
    };

    let mut bytes = vec![(mode << 4) | dp];
    if !ints.is_empty() {
        encode_varint(zigzag_encode(ints[0]).ok()?, &mut bytes);
        if ints.len() > 1 {
            let mut prev_d = ints[1] - ints[0];
            encode_varint(zigzag_encode(prev_d).ok()?, &mut bytes);
            for i in 2..ints.len() {
                let d = ints[i] - ints[i - 1];
                encode_varint(zigzag_encode(d - prev_d).ok()?, &mut bytes);
                prev_d = d;
            }
        }
    }
    Some(bytes)
}

pub fn encode_motion_payload(payload: &MotionPayload) -> Result<Vec<u8>, String> {
    let (is_phased, fwd_len, frames): (bool, usize, Vec<&str>) = match payload {
        MotionPayload::Linear(f) => (false, f.len(), f.iter().map(String::as_str).collect()),
        MotionPayload::Phased { f, r } => {
            let mut all: Vec<&str> = Vec::with_capacity(f.len() + r.len());
            all.extend(f.iter().map(String::as_str));
            all.extend(r.iter().map(String::as_str));
            (true, f.len(), all)
        }
    };

    struct Skel {
        parts: Vec<String>,
        num_rows: Vec<Vec<String>>,
    }

    let mut skel_map: HashMap<String, usize> = HashMap::new();
    let mut skels: Vec<Skel> = Vec::new();
    let mut frame_skel_ids: Vec<usize> = Vec::with_capacity(frames.len());

    for frame in &frames {
        let (parts, nums) = split_numbers(frame);
        let key = parts.join("\0");
        let sid = if let Some(&id) = skel_map.get(&key) {
            id
        } else {
            let id = skels.len();
            skel_map.insert(key, id);
            skels.push(Skel {
                parts,
                num_rows: Vec::new(),
            });
            id
        };
        skels[sid].num_rows.push(nums);
        frame_skel_ids.push(sid);
    }

    let mut out = Vec::new();
    out.extend_from_slice(KM01_MAGIC);
    out.push(if is_phased { 1 } else { 0 });
    encode_varint(fwd_len as u64, &mut out);
    encode_varint(frames.len() as u64, &mut out);
    encode_varint(skels.len() as u64, &mut out);
    if skels.len() > 1 {
        for &sid in &frame_skel_ids {
            encode_varint(sid as u64, &mut out);
        }
    }

    for skel in &skels {
        let slot_count = skel.num_rows[0].len();
        let mut skel_parts: Vec<String> = Vec::new();
        let mut var_slots: Vec<Vec<String>> = Vec::new();
        let mut cur = skel.parts[0].clone();

        for s in 0..slot_count {
            let first = &skel.num_rows[0][s];
            let constant = skel.num_rows[1..].iter().all(|row| &row[s] == first);
            if constant {
                cur.push_str(first);
                cur.push_str(&skel.parts[s + 1]);
            } else {
                skel_parts.push(cur);
                var_slots.push(skel.num_rows.iter().map(|row| row[s].clone()).collect());
                cur = skel.parts[s + 1].clone();
            }
        }
        skel_parts.push(cur);

        encode_varint(skel_parts.len() as u64, &mut out);
        for sp in &skel_parts {
            let bytes = sp.as_bytes();
            encode_varint(bytes.len() as u64, &mut out);
            out.extend_from_slice(bytes);
        }

        for vals in &var_slots {
            if let Some(encoded) = try_encode_numeric_slot(vals) {
                out.push(1);
                encode_varint(encoded.len() as u64, &mut out);
                out.extend_from_slice(&encoded);
            } else {
                out.push(0);
                for v in vals {
                    let bytes = v.as_bytes();
                    encode_varint(bytes.len() as u64, &mut out);
                    out.extend_from_slice(bytes);
                }
            }
        }
    }

    Ok(out)
}

pub fn decode_motion_payload(buf: &[u8]) -> Result<MotionPayload, String> {
    if buf.len() < 5 || &buf[0..4] != KM01_MAGIC {
        return Err("Invalid KM01 magic header".to_string());
    }
    let mut off = 4;
    let kind = buf[off];
    off += 1;
    let fwd_len = decode_varint(buf, &mut off)? as usize;
    let total_frames = decode_varint(buf, &mut off)? as usize;
    let skel_count = decode_varint(buf, &mut off)? as usize;

    let mut frame_skel_ids = vec![0usize; total_frames];
    let mut skel_frame_counts = vec![0usize; skel_count];
    if skel_count > 1 {
        for slot in &mut frame_skel_ids {
            let sid = decode_varint(buf, &mut off)? as usize;
            *slot = sid;
            skel_frame_counts[sid] += 1;
        }
    } else if skel_count == 1 {
        skel_frame_counts[0] = total_frames;
    }

    let mut skel_frames: Vec<Vec<String>> = Vec::with_capacity(skel_count);
    for sid in 0..skel_count {
        let n_frames = skel_frame_counts[sid];
        let part_count = decode_varint(buf, &mut off)? as usize;
        let mut parts = Vec::with_capacity(part_count);
        for _ in 0..part_count {
            let len = decode_varint(buf, &mut off)? as usize;
            let s = std::str::from_utf8(&buf[off..off + len])
                .map_err(|e| format!("KM01 invalid UTF-8: {e}"))?
                .to_string();
            off += len;
            parts.push(s);
        }
        let slot_count = part_count.saturating_sub(1);
        let mut slot_values: Vec<Vec<String>> = Vec::with_capacity(slot_count);
        for _ in 0..slot_count {
            let slot_kind = buf[off];
            off += 1;
            if slot_kind == 1 {
                let byte_len = decode_varint(buf, &mut off)? as usize;
                let end = off + byte_len;
                let flags = buf[off];
                off += 1;
                let mode = flags >> 4;
                let dp = flags & 0x0f;
                let scale: i128 = 10_i128.pow(dp as u32);
                let trim = mode == 1;
                let mut vals = Vec::with_capacity(n_frames);
                if n_frames > 0 {
                    let mut v = zigzag_decode(decode_varint(buf, &mut off)?);
                    vals.push(format_scaled(v, scale, dp, trim));
                    if n_frames > 1 {
                        let mut d = zigzag_decode(decode_varint(buf, &mut off)?);
                        v += d;
                        vals.push(format_scaled(v, scale, dp, trim));
                        for _ in 2..n_frames {
                            let dd = zigzag_decode(decode_varint(buf, &mut off)?);
                            d += dd;
                            v += d;
                            vals.push(format_scaled(v, scale, dp, trim));
                        }
                    }
                }
                if off != end {
                    return Err(format!("KM01 numeric slot length mismatch: {off} != {end}"));
                }
                slot_values.push(vals);
            } else if slot_kind == 0 {
                let mut vals = Vec::with_capacity(n_frames);
                for _ in 0..n_frames {
                    let len = decode_varint(buf, &mut off)? as usize;
                    let s = std::str::from_utf8(&buf[off..off + len])
                        .map_err(|e| format!("KM01 invalid UTF-8: {e}"))?
                        .to_string();
                    off += len;
                    vals.push(s);
                }
                slot_values.push(vals);
            } else {
                return Err(format!("Unknown KM01 slot kind: {slot_kind}"));
            }
        }

        let mut built = Vec::with_capacity(n_frames);
        for k in 0..n_frames {
            let mut s = parts[0].clone();
            for slot in 0..slot_count {
                s.push_str(&slot_values[slot][k]);
                s.push_str(&parts[slot + 1]);
            }
            built.push(s);
        }
        skel_frames.push(built);
    }

    let mut cursors = vec![0usize; skel_count];
    let mut all_frames = Vec::with_capacity(total_frames);
    for &sid in &frame_skel_ids {
        all_frames.push(skel_frames[sid][cursors[sid]].clone());
        cursors[sid] += 1;
    }

    match kind {
        0 => Ok(MotionPayload::Linear(all_frames)),
        1 => {
            let r = all_frames.split_off(fwd_len);
            Ok(MotionPayload::Phased { f: all_frames, r })
        }
        _ => Err(format!("Unknown KM01 kind: {kind}")),
    }
}

pub fn pack_block_archive(records: &[Vec<u8>], block_size: usize) -> Result<Vec<u8>, String> {
    let count = records.len();
    let block_count = count.div_ceil(block_size);
    let mut compressed_blocks: Vec<Vec<u8>> = Vec::with_capacity(block_count);

    for b in 0..block_count {
        let start = b * block_size;
        let end = (start + block_size).min(count);
        let slice = &records[start..end];
        let mut raw_block = Vec::with_capacity(2 + slice.len() * 4);
        raw_block.extend_from_slice(&(slice.len() as u16).to_le_bytes());
        for rec in slice {
            raw_block.extend_from_slice(&(rec.len() as u32).to_le_bytes());
        }
        for rec in slice {
            raw_block.extend_from_slice(rec);
        }
        compressed_blocks.push(zlib_deflate_best(&raw_block)?);
    }

    let mut out = Vec::new();
    out.extend_from_slice(KB01_MAGIC);
    out.extend_from_slice(&(count as u32).to_le_bytes());
    out.extend_from_slice(&(block_size as u16).to_le_bytes());
    out.extend_from_slice(&(block_count as u16).to_le_bytes());

    let mut offset: u32 = 0;
    for block in &compressed_blocks {
        out.extend_from_slice(&offset.to_le_bytes());
        offset += block.len() as u32;
    }
    out.extend_from_slice(&offset.to_le_bytes());

    for block in compressed_blocks {
        out.extend_from_slice(&block);
    }
    Ok(out)
}

pub fn unpack_block_archive(archive: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    if archive.len() < 16 || &archive[0..4] != KB01_MAGIC {
        return Err("Invalid KB01 magic header".to_string());
    }
    let count = u32::from_le_bytes(archive[4..8].try_into().unwrap()) as usize;
    let block_count = u16::from_le_bytes(archive[10..12].try_into().unwrap()) as usize;
    let payload_base = 12 + (block_count + 1) * 4;
    let mut records = Vec::with_capacity(count);

    for b in 0..block_count {
        let start_off =
            u32::from_le_bytes(archive[12 + b * 4..16 + b * 4].try_into().unwrap()) as usize;
        let end_off = u32::from_le_bytes(
            archive[12 + (b + 1) * 4..16 + (b + 1) * 4]
                .try_into()
                .unwrap(),
        ) as usize;
        let raw = zlib_inflate(&archive[payload_base + start_off..payload_base + end_off])?;
        let rec_count = u16::from_le_bytes(raw[0..2].try_into().unwrap()) as usize;
        let mut data_off = 2 + rec_count * 4;
        for i in 0..rec_count {
            let len = u32::from_le_bytes(raw[2 + i * 4..6 + i * 4].try_into().unwrap()) as usize;
            records.push(raw[data_off..data_off + len].to_vec());
            data_off += len;
        }
    }

    if records.len() != count {
        return Err(format!(
            "KB01 count mismatch: decoded {}, header says {count}",
            records.len()
        ));
    }
    Ok(records)
}

/// Parses the generated `MOTION_NAMES` table from `crates/nsh-icons-kubai-motion/src/names.rs`
/// and verifies strict ascending uniqueness.
pub fn parse_motion_names(src: &str) -> Result<Vec<String>, String> {
    let start = src
        .find("pub const MOTION_NAMES:")
        .ok_or("missing MOTION_NAMES declaration")?;
    let body_start = src[start..]
        .find("= &[")
        .map(|i| start + i + 4)
        .ok_or("missing MOTION_NAMES slice body")?;
    let body_end = src[body_start..]
        .find("];")
        .map(|i| body_start + i)
        .ok_or("unterminated MOTION_NAMES slice")?;

    let mut names = Vec::new();
    for line in src[body_start..body_end].lines() {
        let trimmed = line.trim().trim_end_matches(',').trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let name: String = serde_json::from_str(trimmed)
            .map_err(|e| format!("invalid MOTION_NAMES entry {trimmed:?}: {e}"))?;
        if let Some(prev) = names.last()
            && prev >= &name
        {
            return Err(format!(
                "MOTION_NAMES must be strictly sorted and unique: {prev:?} >= {name:?}"
            ));
        }
        names.push(name);
    }
    Ok(names)
}

/// Merges newly generated `(name, km01)` records with existing published records so that
/// within a SemVer-compatible series (`0.2.x`), previously published icon names are never
/// dropped when upstream removes or renames an icon. Pass `prune = true` only on a
/// breaking version bump.
pub fn merge_additive_motion_records(
    fresh: impl IntoIterator<Item = (String, Vec<u8>)>,
    existing: Option<(Vec<String>, Vec<Vec<u8>>)>,
    prune: bool,
) -> Result<(Vec<String>, Vec<Vec<u8>>, usize), String> {
    let mut merged: BTreeMap<String, Vec<u8>> = fresh.into_iter().collect();
    let mut preserved = 0usize;
    if !prune && let Some((old_names, old_records)) = existing {
        if old_names.len() != old_records.len() {
            return Err(format!(
                "existing motion archive count mismatch: names={}, records={}",
                old_names.len(),
                old_records.len()
            ));
        }
        for (name, bytes) in old_names.into_iter().zip(old_records) {
            if !merged.contains_key(&name) {
                merged.insert(name, bytes);
                preserved += 1;
            }
        }
    }
    let (names, records): (Vec<String>, Vec<Vec<u8>>) = merged.into_iter().unzip();
    Ok((names, records, preserved))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn additive_motion_merge_preserves_retired_names_and_updates_existing() {
        let existing = (
            vec![
                "alpha".to_string(),
                "legacy".to_string(),
                "zeta".to_string(),
            ],
            vec![
                b"old-alpha".to_vec(),
                b"old-legacy".to_vec(),
                b"old-zeta".to_vec(),
            ],
        );
        let fresh = vec![
            ("alpha".to_string(), b"new-alpha".to_vec()),
            ("beta".to_string(), b"new-beta".to_vec()),
        ];

        let (names, records, preserved) =
            merge_additive_motion_records(fresh.clone(), Some(existing.clone()), false).unwrap();
        assert_eq!(preserved, 2);
        assert_eq!(names, vec!["alpha", "beta", "legacy", "zeta"]);
        assert_eq!(
            records,
            vec![
                b"new-alpha".to_vec(),
                b"new-beta".to_vec(),
                b"old-legacy".to_vec(),
                b"old-zeta".to_vec(),
            ]
        );

        let (pruned_names, pruned_records, pruned_preserved) =
            merge_additive_motion_records(fresh, Some(existing), true).unwrap();
        assert_eq!(pruned_preserved, 0);
        assert_eq!(pruned_names, vec!["alpha", "beta"]);
        assert_eq!(
            pruned_records,
            vec![b"new-alpha".to_vec(), b"new-beta".to_vec()]
        );

        let rendered = format!(
            "pub const MOTION_NAMES: &[&str] = &[\n{}\n];\n",
            names
                .iter()
                .map(|n| format!("    {n:?},"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(parse_motion_names(&rendered).unwrap(), names);
    }

    #[test]
    fn km01_and_kb01_round_trip() {
        let linear = MotionPayload::Linear(vec![
            r#"<path d="M0 0.00 L10 10.50" opacity="1"/>"#.to_string(),
            r#"<path d="M1 0.25 L11 10.75" opacity="0.5"/>"#.to_string(),
            r#"<path d="M2 0.50 L12 11.00" opacity="0"/>"#.to_string(),
        ]);
        let enc = encode_motion_payload(&linear).unwrap();
        assert_eq!(decode_motion_payload(&enc).unwrap(), linear);

        let phased = MotionPayload::Phased {
            f: vec![
                r#"<g transform=""><path d="M1 2V5"/></g>"#.to_string(),
                r#"<g transform="translate(1.5 -0.25)"><path d="M1 2L3.5 5.25"/></g>"#.to_string(),
                r#"<g transform="translate(3 -0.5)"><path d="M1 2L6 5.5"/></g>"#.to_string(),
            ],
            r: vec![
                r#"<g transform="translate(1.5 -0.25)"><path d="M1 2L3.5 5.25"/></g>"#.to_string(),
                r#"<g transform=""><path d="M1 2V5"/></g>"#.to_string(),
            ],
        };
        let enc_p = encode_motion_payload(&phased).unwrap();
        assert_eq!(decode_motion_payload(&enc_p).unwrap(), phased);

        let records = vec![b"alpha".to_vec(), b"beta".to_vec(), b"gamma".to_vec()];
        let packed = pack_block_archive(&records, 2).unwrap();
        let unpacked = unpack_block_archive(&packed).unwrap();
        assert_eq!(unpacked, records);
    }
}
