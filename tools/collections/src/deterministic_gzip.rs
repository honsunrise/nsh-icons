//! Canonical gzip framing for bytes that are locked, digested or published.
//! RFC 1952 unknown OS byte (`0xff`) + MTIME 0 ensures host-independent headers.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::{GzEncoder, ZlibEncoder};
use sha2::{Digest, Sha256};

/// RFC 1952 "unknown" OS id: the only platform-neutral header value.
pub const GZIP_OS_UNKNOWN: u8 = 0xff;

pub fn gzip_deterministic(input: &[u8], level: Compression) -> Result<Vec<u8>, String> {
    let mut enc = GzEncoder::new(Vec::new(), level);
    enc.write_all(input).map_err(|e| e.to_string())?;
    let mut compressed = enc.finish().map_err(|e| e.to_string())?;
    if compressed.len() < 10 {
        return Err("gzip output shorter than 10-byte header".to_string());
    }
    compressed[4..8].copy_from_slice(&0u32.to_le_bytes());
    compressed[9] = GZIP_OS_UNKNOWN;
    Ok(compressed)
}

pub fn gunzip(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = GzDecoder::new(input);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn zlib_deflate(input: &[u8], level: Compression) -> Result<Vec<u8>, String> {
    let mut enc = ZlibEncoder::new(Vec::new(), level);
    enc.write_all(input).map_err(|e| e.to_string())?;
    enc.finish().map_err(|e| e.to_string())
}

pub fn zlib_inflate(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = ZlibDecoder::new(input);
    let mut out = Vec::new();
    dec.read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_gzip_header_and_round_trip() {
        let metadata = b"{\"schema\":1,\"prefix\":\"demo\",\"source\":{\"files\":[]}}\n";
        let bytes = gzip_deterministic(metadata, Compression::best()).unwrap();
        assert_eq!(GZIP_OS_UNKNOWN, 0xff);
        assert_eq!(&bytes[0..2], &[0x1f, 0x8b]);
        assert_eq!(bytes[2], 8);
        assert_eq!(bytes[3], 0);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 0);
        assert_eq!(bytes[9], GZIP_OS_UNKNOWN);
        assert_eq!(gunzip(&bytes).unwrap(), metadata);
        assert_eq!(gzip_deterministic(metadata, Compression::best()).unwrap(), bytes);
    }
}
