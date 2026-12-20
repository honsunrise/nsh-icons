//! Cross-platform verification for zlib-encoded collection shards and canonical
//! gzip snapshots. Compares decompressed payloads when bitstreams differ across zlib builds.

use crate::deterministic_gzip::{GZIP_OS_UNKNOWN, gunzip, zlib_inflate};
use crate::generator::{CollectionRecord, RECORD_LEN};

fn inflate_equal(actual_compressed: &[u8], expected_compressed: &[u8]) -> bool {
    if actual_compressed == expected_compressed {
        return true;
    }
    match (zlib_inflate(actual_compressed), zlib_inflate(expected_compressed)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

pub fn shard_matches_records(
    actual_index: &[u8],
    actual_names: &[u8],
    actual_payload: &[u8],
    expected_records: &[CollectionRecord],
) -> bool {
    if actual_index.len() != expected_records.len() * RECORD_LEN {
        return false;
    }

    let mut expected_name_offset = 0usize;
    let mut expected_payload_offset = 0usize;

    for (i, record) in expected_records.iter().enumerate() {
        let base = i * RECORD_LEN;
        let name_offset =
            u32::from_le_bytes(actual_index[base..base + 4].try_into().unwrap()) as usize;
        let name_len =
            u16::from_le_bytes(actual_index[base + 4..base + 6].try_into().unwrap()) as usize;
        let category_set =
            u16::from_le_bytes(actual_index[base + 6..base + 8].try_into().unwrap()) as usize;
        let raw_offset =
            u32::from_le_bytes(actual_index[base + 8..base + 12].try_into().unwrap()) as usize;
        let raw_len =
            u32::from_le_bytes(actual_index[base + 12..base + 16].try_into().unwrap()) as usize;
        let static_offset =
            u32::from_le_bytes(actual_index[base + 16..base + 20].try_into().unwrap()) as usize;
        let static_len =
            u32::from_le_bytes(actual_index[base + 20..base + 24].try_into().unwrap()) as usize;

        let expected_name = record.name.as_bytes();
        if name_offset != expected_name_offset
            || name_len != expected_name.len()
            || category_set != record.category_set
        {
            return false;
        }
        if name_offset + name_len > actual_names.len() {
            return false;
        }
        if &actual_names[name_offset..name_offset + name_len] != expected_name {
            return false;
        }
        expected_name_offset += name_len;

        if raw_offset != expected_payload_offset || raw_offset + raw_len > actual_payload.len() {
            return false;
        }
        let actual_raw = &actual_payload[raw_offset..raw_offset + raw_len];
        if !inflate_equal(actual_raw, &record.raw) {
            return false;
        }
        expected_payload_offset += raw_len;

        match &record.static_pose {
            None if record.is_animated => {
                if static_offset != raw_offset || static_len != raw_len {
                    return false;
                }
            }
            None => {
                if static_offset != 0 || static_len != 0 {
                    return false;
                }
            }
            Some(expected_static) => {
                if static_offset != expected_payload_offset
                    || static_offset + static_len > actual_payload.len()
                {
                    return false;
                }
                let actual_static = &actual_payload[static_offset..static_offset + static_len];
                if !inflate_equal(actual_static, expected_static) {
                    return false;
                }
                expected_payload_offset += static_len;
            }
        }
    }

    expected_name_offset == actual_names.len() && expected_payload_offset == actual_payload.len()
}

pub fn gzip_matches_content(actual_gz: &[u8], expected_uncompressed: &[u8]) -> bool {
    if actual_gz.len() < 18 {
        return false;
    }
    if actual_gz[0] != 0x1f
        || actual_gz[1] != 0x8b
        || u32::from_le_bytes(actual_gz[4..8].try_into().unwrap()) != 0
        || actual_gz[9] != GZIP_OS_UNKNOWN
    {
        return false;
    }
    gunzip(actual_gz).is_ok_and(|raw| raw == expected_uncompressed)
}
