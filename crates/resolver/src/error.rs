use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    InvalidCoordinate(String),
    InvalidPom { coordinate: String, reason: String },
    InvalidMetadata(String),
    ChecksumMismatch { artifact: String, expected: String, actual: String },
    InvalidChecksum(String),
    InsecureUrl(String),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCoordinate(value) => write!(f, "invalid Maven coordinate {value:?}"),
            Self::InvalidPom { coordinate, reason } => write!(f, "{coordinate}: invalid POM: {reason}"),
            Self::InvalidMetadata(reason) => write!(f, "invalid version metadata: {reason}"),
            Self::ChecksumMismatch { artifact, expected, actual } => {
                write!(f, "{artifact}: checksum mismatch (expected {expected}, got {actual})")
            }
            Self::InvalidChecksum(value) => write!(f, "invalid checksum {value:?}"),
            Self::InsecureUrl(url) => write!(f, "refusing non-HTTPS URL {url}"),
        }
    }
}

impl std::error::Error for ResolveError {}
