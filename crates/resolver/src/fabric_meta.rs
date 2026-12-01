use serde::Deserialize;

use crate::{Checksum, Coordinate, ResolveError};

pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub const FABRIC_MAVEN: &str = "https://maven.fabricmc.net";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderLibrary {
    pub coordinate: Coordinate,
    pub url: String,
    pub checksum: Option<Checksum>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderRelease {
    pub loader: Coordinate,
    pub stable: bool,
    pub intermediary: Coordinate,
    pub libraries: Vec<LoaderLibrary>,
}

impl LoaderRelease {
    pub fn has_intermediary(&self) -> bool {
        self.intermediary.version != "0.0.0"
    }
}

#[derive(Deserialize)]
struct RawEntry {
    loader: RawArtifact,
    intermediary: RawArtifact,
    #[serde(rename = "launcherMeta")]
    launcher_meta: RawLauncherMeta,
}

#[derive(Deserialize)]
struct RawArtifact {
    maven: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Deserialize)]
struct RawLauncherMeta {
    libraries: RawLibraries,
}

#[derive(Deserialize)]
struct RawLibraries {
    #[serde(default)]
    common: Vec<RawLibrary>,
    #[serde(default)]
    client: Vec<RawLibrary>,
}

#[derive(Deserialize)]
struct RawLibrary {
    name: String,
    url: Option<String>,
    sha1: Option<String>,
    sha256: Option<String>,
}

pub fn loader_versions_url(game_version: &str) -> String {
    format!("{FABRIC_META}/versions/loader/{game_version}")
}

pub fn parse_loader_versions(json: &[u8]) -> Result<Vec<LoaderRelease>, ResolveError> {
    let entries: Vec<RawEntry> = serde_json::from_slice(json).map_err(|error| ResolveError::InvalidMetadata(error.to_string()))?;
    entries
        .into_iter()
        .filter(|entry| {
            let libraries = &entry.launcher_meta.libraries;
            libraries
                .common
                .iter()
                .chain(&libraries.client)
                .all(|library| library.url.as_deref().is_some_and(|url| url.starts_with("https://")))
        })
        .map(|entry| {
            let libraries = entry
                .launcher_meta
                .libraries
                .common
                .into_iter()
                .chain(entry.launcher_meta.libraries.client)
                .map(|library| {
                    let base = library.url.unwrap_or_default();
                    if !base.starts_with("https://") {
                        return Err(ResolveError::InsecureUrl(base));
                    }
                    let coordinate = Coordinate::parse(&library.name)?;
                    let checksum = match (library.sha256.as_deref(), library.sha1.as_deref()) {
                        (Some(sha256), _) => Some(Checksum::sha256(sha256)?),
                        (None, Some(sha1)) => Some(Checksum::sha1(sha1)?),
                        (None, None) => None,
                    };
                    let url = format!("{}/{}", base.trim_end_matches('/'), coordinate.path());
                    Ok(LoaderLibrary { coordinate, url, checksum })
                })
                .collect::<Result<Vec<_>, ResolveError>>()?;
            Ok(LoaderRelease {
                loader: Coordinate::parse(&entry.loader.maven)?,
                stable: entry.loader.stable,
                intermediary: Coordinate::parse(&entry.intermediary.maven)?,
                libraries,
            })
        })
        .collect()
}
