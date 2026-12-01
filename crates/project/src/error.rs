use std::fmt;

use modulus_archive::ArchiveError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    InvalidConfig(String),
    InvalidField { field: &'static str, reason: String },
    MissingConfig,
    Archive(ArchiveError),
    TooLarge(String),
}

impl fmt::Display for ProjectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(reason) => write!(f, "modulus.toml: {reason}"),
            Self::InvalidField { field, reason } => write!(f, "modulus.toml: {field}: {reason}"),
            Self::MissingConfig => f.write_str("the project has no modulus.toml at its root"),
            Self::Archive(error) => error.fmt(f),
            Self::TooLarge(what) => write!(f, "{what} exceeds the project size limit"),
        }
    }
}

impl std::error::Error for ProjectError {}

impl From<ArchiveError> for ProjectError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}
