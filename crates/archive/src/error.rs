use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveError {
    UnsafePath { path: String, reason: &'static str },
    NotAnArchive,
    Truncated { what: &'static str },
    Unsupported { feature: &'static str, path: Option<String> },
    DuplicateEntry(String),
    HeaderMismatch(String),
    ChecksumMismatch(String),
    SizeMismatch(String),
    LimitExceeded { limit: &'static str, path: Option<String> },
    Corrupt { path: String, reason: String },
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsafePath { path, reason } => write!(f, "unsafe archive path {path:?}: {reason}"),
            Self::NotAnArchive => f.write_str("not a ZIP archive"),
            Self::Truncated { what } => write!(f, "archive is truncated ({what})"),
            Self::Unsupported { feature, path: Some(path) } => write!(f, "{path}: unsupported {feature}"),
            Self::Unsupported { feature, path: None } => write!(f, "unsupported {feature}"),
            Self::DuplicateEntry(path) => write!(f, "duplicate entry {path}"),
            Self::HeaderMismatch(path) => write!(f, "{path}: local header disagrees with central directory"),
            Self::ChecksumMismatch(path) => write!(f, "{path}: CRC-32 mismatch"),
            Self::SizeMismatch(path) => write!(f, "{path}: decompressed size does not match the header"),
            Self::LimitExceeded { limit, path: Some(path) } => write!(f, "{path}: exceeds {limit}"),
            Self::LimitExceeded { limit, path: None } => write!(f, "archive exceeds {limit}"),
            Self::Corrupt { path, reason } => write!(f, "{path}: {reason}"),
        }
    }
}

impl std::error::Error for ArchiveError {}
