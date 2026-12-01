use std::fmt;

use modulus_archive::ArchiveError;
use modulus_classfile::ClassFileError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemapError {
    ClassFile { class: String, error: ClassFileError },
    Malformed { class: String, reason: String },
    UnknownNamespace(String),
    Archive(ArchiveError),
}

impl fmt::Display for RemapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ClassFile { class, error } => write!(f, "{class}: {error}"),
            Self::Malformed { class, reason } => write!(f, "{class}: {reason}"),
            Self::UnknownNamespace(namespace) => write!(f, "mapping has no namespace {namespace}"),
            Self::Archive(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RemapError {}

impl From<ArchiveError> for RemapError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}
