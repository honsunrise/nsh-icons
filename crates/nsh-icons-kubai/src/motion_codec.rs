//! Binary decoders for Kubai Layered block archives (`KB01`) and lossless
//! delta-encoded motion payloads (`KM01`).

use std::borrow::Cow;
use std::fmt::Write as _;
use std::io::Read as _;

#[cfg(feature = "data")]
const KB01_MAGIC: &[u8; 4] = b"KB01";
const KM01_MAGIC: &[u8; 4] = b"KM01";

/// Decoded raw SVG template frames before palette token substitution.
pub(crate) enum DecodedMotion {
    Linear(Vec<String>),
    Phased { f: Vec<String>, r: Vec<String> },
}

/// Lightweight motion metadata read directly from the `KM01` header without
/// reconstructing SVG frames.
pub(crate) enum MotionSummary {
    Linear {
        frame_count: usize,
    },
    Phased {
        forward_count: usize,
        reverse_count: usize,
    },
}

/// Extracts record `index` from a `KB01` block-compressed archive.
#[cfg(feature = "data")]
pub(crate) fn extract_block_record(archive: &[u8], index: usize) -> Vec<u8> {
    assert!(
        archive.len() >= 16 && &archive[..4] == KB01_MAGIC,
        "invalid KB01 block archive header"
    );
    let count = u32::from_le_bytes(archive[4..8].try_into().unwrap()) as usize;
    let block_size = u16::from_le_bytes(archive[8..10].try_into().unwrap()) as usize;
    let block_count = u16::from_le_bytes(archive[10..12].try_into().unwrap()) as usize;
    assert!(index < count, "KB01 index {index} out of bounds ({count})");

    let block_idx = index / block_size;
    let in_block = index % block_size;
    assert!(
        block_idx < block_count,
        "KB01 block {block_idx} out of bounds"
    );

    let payload_base = 12 + (block_count + 1) * 4;
    let off_pos = 12 + block_idx * 4;
    let start = payload_base
        + u32::from_le_bytes(archive[off_pos..off_pos + 4].try_into().unwrap()) as usize;
    let end = payload_base
        + u32::from_le_bytes(archive[off_pos + 4..off_pos + 8].try_into().unwrap()) as usize;

    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(&archive[start..end])
        .read_to_end(&mut raw)
        .expect("KB01 block is valid zlib");

    let rec_count = u16::from_le_bytes(raw[0..2].try_into().unwrap()) as usize;
    assert!(in_block < rec_count, "KB01 record {in_block} out of bounds");

    let mut data_off = 2 + rec_count * 4;
    for i in 0..in_block {
        let len_pos = 2 + i * 4;
        data_off += u32::from_le_bytes(raw[len_pos..len_pos + 4].try_into().unwrap()) as usize;
    }
    let len_pos = 2 + in_block * 4;
    let rec_len = u32::from_le_bytes(raw[len_pos..len_pos + 4].try_into().unwrap()) as usize;
    raw[data_off..data_off + rec_len].to_vec()
}

/// Decodes a rest template from either raw SVG markup (`<...`) or a
/// zlib-compressed UTF-8 buffer.
pub(crate) fn decode_rest_template(bytes: &[u8]) -> Cow<'_, str> {
    if bytes.starts_with(b"<") {
        Cow::Borrowed(std::str::from_utf8(bytes).expect("raw rest template is UTF-8"))
    } else {
        Cow::Owned(crate::inflate(bytes))
    }
}

/// Decodes a Layered motion payload from raw `KM01`, zlib-compressed `KM01`,
/// or legacy zlib-compressed JSON.
pub(crate) fn decode_motion(bytes: &[u8]) -> DecodedMotion {
    if bytes.starts_with(KM01_MAGIC) {
        return decode_km01(bytes);
    }
    let inflated = inflate_bytes(bytes);
    if inflated.starts_with(KM01_MAGIC) {
        return decode_km01(&inflated);
    }
    let text = String::from_utf8(inflated).expect("legacy motion payload is UTF-8 JSON");
    decode_legacy_json(&text)
}

/// Inspects a Layered motion payload to determine its playback timing and
/// frame counts. For `KM01` inputs, only the header is parsed.
pub(crate) fn summarize_motion(bytes: &[u8]) -> MotionSummary {
    if bytes.starts_with(KM01_MAGIC) {
        return summarize_km01(bytes);
    }
    let inflated = inflate_bytes(bytes);
    if inflated.starts_with(KM01_MAGIC) {
        return summarize_km01(&inflated);
    }
    let text = String::from_utf8(inflated).expect("legacy motion payload is UTF-8 JSON");
    match decode_legacy_json(&text) {
        DecodedMotion::Linear(f) => MotionSummary::Linear {
            frame_count: f.len(),
        },
        DecodedMotion::Phased { f, r } => MotionSummary::Phased {
            forward_count: f.len(),
            reverse_count: r.len(),
        },
    }
}

fn inflate_bytes(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .read_to_end(&mut out)
        .expect("embedded motion payload is valid zlib");
    out
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum LegacyMotionPayload {
    Linear(Vec<String>),
    Phased { f: Vec<String>, r: Vec<String> },
}

fn decode_legacy_json(data: &str) -> DecodedMotion {
    let payload: LegacyMotionPayload =
        serde_json::from_str(data).expect("motion data is a JSON frame array or phased object");
    match payload {
        LegacyMotionPayload::Linear(f) => DecodedMotion::Linear(f),
        LegacyMotionPayload::Phased { f, r } => DecodedMotion::Phased { f, r },
    }
}

struct Reader<'a> {
    buf: &'a [u8],
    off: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8], off: usize) -> Self {
        Self { buf, off }
    }

    fn u8(&mut self) -> u8 {
        let b = self.buf[self.off];
        self.off += 1;
        b
    }

    fn varint(&mut self) -> u64 {
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.u8();
            result |= ((b & 0x7f) as u64) << shift;
            if (b & 0x80) == 0 {
                return result;
            }
            shift += 7;
            assert!(shift < 64, "KM01 varint overflow");
        }
    }

    fn usize(&mut self) -> usize {
        self.varint() as usize
    }

    fn bytes(&mut self, len: usize) -> &'a [u8] {
        let slice = &self.buf[self.off..self.off + len];
        self.off += len;
        slice
    }

    fn str(&mut self, len: usize) -> &'a str {
        std::str::from_utf8(self.bytes(len)).expect("KM01 string is UTF-8")
    }
}

fn zigzag_decode(u: u64) -> i64 {
    ((u >> 1) as i64) ^ -((u & 1) as i64)
}

fn push_scaled(out: &mut String, value: i64, dp: u8, trim: bool) {
    if dp == 0 {
        let _ = write!(out, "{value}");
        return;
    }
    let scale = 10i64.pow(dp as u32);
    if value < 0 {
        out.push('-');
    }
    let abs = value.unsigned_abs();
    let int_part = abs / (scale as u64);
    let frac_part = abs % (scale as u64);
    let start = out.len();
    let _ = write!(out, "{int_part}.{frac_part:0width$}", width = dp as usize);
    if trim {
        while out.ends_with('0') && out.len() > start {
            out.pop();
        }
        if out.ends_with('.') {
            out.pop();
        }
    }
}

fn summarize_km01(buf: &[u8]) -> MotionSummary {
    assert!(
        buf.len() >= 5 && &buf[..4] == KM01_MAGIC,
        "invalid KM01 header"
    );
    let mut r = Reader::new(buf, 4);
    let kind = r.u8();
    let fwd_len = r.usize();
    let total_frames = r.usize();
    match kind {
        0 => MotionSummary::Linear {
            frame_count: total_frames,
        },
        1 => MotionSummary::Phased {
            forward_count: fwd_len,
            reverse_count: total_frames.saturating_sub(fwd_len),
        },
        other => panic!("unknown KM01 kind {other}"),
    }
}

fn decode_km01(buf: &[u8]) -> DecodedMotion {
    assert!(
        buf.len() >= 5 && &buf[..4] == KM01_MAGIC,
        "invalid KM01 header"
    );
    let mut r = Reader::new(buf, 4);
    let kind = r.u8();
    let fwd_len = r.usize();
    let total_frames = r.usize();
    let skel_count = r.usize();

    let mut frame_skel_ids = vec![0usize; total_frames];
    let mut skel_frame_counts = vec![0usize; skel_count];
    if skel_count > 1 {
        for slot in &mut frame_skel_ids {
            let sid = r.usize();
            *slot = sid;
            skel_frame_counts[sid] += 1;
        }
    } else if skel_count == 1 {
        skel_frame_counts[0] = total_frames;
    }

    let mut skel_frames: Vec<Vec<String>> = Vec::with_capacity(skel_count);
    for &n_frames in &skel_frame_counts {
        let part_count = r.usize();
        let mut parts: Vec<&str> = Vec::with_capacity(part_count);
        let mut base_len = 0usize;
        for _ in 0..part_count {
            let len = r.usize();
            base_len += len;
            parts.push(r.str(len));
        }

        let slot_count = part_count - 1;
        enum SlotData<'a> {
            Numeric {
                dp: u8,
                trim: bool,
                values: Vec<i64>,
            },
            Raw(Vec<&'a str>),
        }

        let mut slots: Vec<SlotData<'_>> = Vec::with_capacity(slot_count);
        for _ in 0..slot_count {
            let slot_kind = r.u8();
            match slot_kind {
                1 => {
                    let byte_len = r.usize();
                    let end = r.off + byte_len;
                    let flags = r.u8();
                    let trim = (flags >> 4) == 1;
                    let dp = flags & 0x0f;
                    let mut values = Vec::with_capacity(n_frames);
                    if n_frames > 0 {
                        let mut v = zigzag_decode(r.varint());
                        values.push(v);
                        if n_frames > 1 {
                            let mut d = zigzag_decode(r.varint());
                            v += d;
                            values.push(v);
                            for _ in 2..n_frames {
                                let dd = zigzag_decode(r.varint());
                                d += dd;
                                v += d;
                                values.push(v);
                            }
                        }
                    }
                    assert_eq!(r.off, end, "KM01 numeric slot length mismatch");
                    slots.push(SlotData::Numeric { dp, trim, values });
                }
                0 => {
                    let mut vals = Vec::with_capacity(n_frames);
                    for _ in 0..n_frames {
                        let len = r.usize();
                        vals.push(r.str(len));
                    }
                    slots.push(SlotData::Raw(vals));
                }
                other => panic!("unknown KM01 slot kind {other}"),
            }
        }

        let mut built = Vec::with_capacity(n_frames);
        for k in 0..n_frames {
            let mut frame = String::with_capacity(base_len + slot_count * 8);
            frame.push_str(parts[0]);
            for (slot_idx, slot) in slots.iter().enumerate() {
                match slot {
                    SlotData::Numeric { dp, trim, values } => {
                        push_scaled(&mut frame, values[k], *dp, *trim);
                    }
                    SlotData::Raw(vals) => {
                        frame.push_str(vals[k]);
                    }
                }
                frame.push_str(parts[slot_idx + 1]);
            }
            built.push(frame);
        }
        skel_frames.push(built);
    }

    let mut skel_iters: Vec<_> = skel_frames.into_iter().map(Vec::into_iter).collect();
    let mut all_frames = Vec::with_capacity(total_frames);
    for sid in frame_skel_ids {
        all_frames.push(
            skel_iters[sid]
                .next()
                .expect("skeleton frame count matches frame_skel_ids"),
        );
    }

    match kind {
        0 => DecodedMotion::Linear(all_frames),
        1 => {
            let reverse = all_frames.split_off(fwd_len);
            DecodedMotion::Phased {
                f: all_frames,
                r: reverse,
            }
        }
        other => panic!("unknown KM01 kind {other}"),
    }
}
