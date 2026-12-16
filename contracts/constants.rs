pub const CONTRACT_SCHEMA_VERSION: &str = "1.0";
pub const LOCKFILE_SCHEMA_VERSION: &str = "1.0";
pub const HASH_ALGORITHM_BLAKE3: &str = "blake3";
pub const NORMALIZATION_V1: &str = "syn_strip_unit_mods_and_reset_anchors_v1";

pub const MAX_PATCH_BYTES_CEILING: usize = 65_536;
pub const MAX_COMPILE_TIMEOUT_SECS_CEILING: u64 = 300;
pub const MIN_PER_TEST_TIMEOUT_MS: u64 = 100;
pub const MAX_LOCAL_RETRIES_CEILING: u8 = 10;
pub const MAX_LINES_CEILING: u8 = 35;
pub const MAX_NESTING_DEPTH_CEILING: u8 = 2;
pub const HYGIENE_MOD_PREFIX: &str = "__abslay_unit_";
pub const ANCHOR_PREFIX: &str = "abslay:unit:";
