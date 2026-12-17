//! Lossless delta-encoded (`KB01` / `KM01`) layered animation payloads for
//! `nsh-icons-kubai`.

/// Block-compressed (`KB01`) archive of `KM01` motion payloads, indexed by
/// `nsh_icons_kubai::Icon` discriminant order.
pub const MOTION_PACK: &[u8] = include_bytes!("../data/motion.bin");
