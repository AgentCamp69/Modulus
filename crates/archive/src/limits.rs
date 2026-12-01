#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadLimits {
    pub max_entries: usize,
    pub max_entry_size: u64,
    pub max_total_size: u64,
    pub max_compression_ratio: u64,
}

impl ReadLimits {
    pub const UNTRUSTED_PROJECT: Self = Self {
        max_entries: 20_000,
        max_entry_size: 64 * 1024 * 1024,
        max_total_size: 512 * 1024 * 1024,
        max_compression_ratio: 200,
    };

    pub const DEPENDENCY: Self = Self {
        max_entries: 60_000,
        max_entry_size: 256 * 1024 * 1024,
        max_total_size: 2 * 1024 * 1024 * 1024,
        max_compression_ratio: 500,
    };
}
