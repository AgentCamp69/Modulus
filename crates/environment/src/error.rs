use std::fmt;

use modulus_mappings::MappingError;
use modulus_remapper::RemapError;
use modulus_resolver::ResolveError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingLibrary {
    pub coordinate: String,
    pub path: String,
    pub sha1: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentError {
    Cancelled,
    MissingLibraries(Vec<MissingLibrary>),
    MissingArtifact(String),
    Verification(ResolveError),
    Mappings(MappingError),
    Remap(RemapError),
    Unsupported(String),
}

impl fmt::Display for EnvironmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("environment preparation was cancelled"),
            Self::MissingLibraries(missing) => {
                write!(f, "{} Minecraft libraries are missing; import them from a Minecraft or Gradle folder:", missing.len())?;
                for library in missing {
                    write!(f, "\n  {} ({}, sha1 {})", library.coordinate, library.path, library.sha1)?;
                }
                Ok(())
            }
            Self::MissingArtifact(name) => write!(f, "required artifact {name} was not provided"),
            Self::Verification(error) => error.fmt(f),
            Self::Mappings(error) => write!(f, "mappings: {error}"),
            Self::Remap(error) => write!(f, "remapping: {error}"),
            Self::Unsupported(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for EnvironmentError {}

impl From<ResolveError> for EnvironmentError {
    fn from(error: ResolveError) -> Self {
        Self::Verification(error)
    }
}

impl From<MappingError> for EnvironmentError {
    fn from(error: MappingError) -> Self {
        Self::Mappings(error)
    }
}

impl From<RemapError> for EnvironmentError {
    fn from(error: RemapError) -> Self {
        Self::Remap(error)
    }
}
