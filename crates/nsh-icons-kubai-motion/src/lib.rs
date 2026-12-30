//! Lossless delta-encoded (`KB01` / `KM01`) layered animation payloads for
//! `nsh-icons-kubai`.

#[rustfmt::skip]
mod names;

pub use names::MOTION_NAMES;

/// Block-compressed (`KB01`) archive of `KM01` motion payloads, aligned with
/// [`MOTION_NAMES`].
pub const MOTION_PACK: &[u8] = include_bytes!("../data/motion.bin");

/// Looks up the [`MOTION_PACK`] record index for a kebab-case icon name.
pub fn index_of(name: &str) -> Option<usize> {
    MOTION_NAMES.binary_search(&name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_names_are_sorted_and_match_kb01_record_count() {
        assert!(MOTION_PACK.len() >= 16 && &MOTION_PACK[..4] == b"KB01");
        let count = u32::from_le_bytes(MOTION_PACK[4..8].try_into().unwrap()) as usize;
        assert_eq!(MOTION_NAMES.len(), count);
        assert!(MOTION_NAMES.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(index_of(MOTION_NAMES[0]), Some(0));
        assert_eq!(index_of(MOTION_NAMES[count - 1]), Some(count - 1));
        assert_eq!(
            index_of("folder"),
            MOTION_NAMES.binary_search(&"folder").ok()
        );
        assert_eq!(index_of("__nonexistent__"), None);
    }
}
