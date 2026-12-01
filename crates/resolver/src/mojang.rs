use serde::Deserialize;

use crate::{Checksum, Coordinate, ResolveError};

pub const VERSION_MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub url: String,
    pub checksum: Checksum,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionReference {
    pub id: String,
    pub kind: String,
    pub url: String,
    pub checksum: Checksum,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Library {
    pub coordinate: Coordinate,
    pub path: String,
    pub download: Download,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinecraftVersion {
    pub id: String,
    pub java_major: u16,
    pub client: Download,
    pub server: Option<Download>,
    pub client_mappings: Option<Download>,
    pub libraries: Vec<Library>,
}

#[derive(Deserialize)]
struct RawManifest {
    versions: Vec<RawReference>,
}

#[derive(Deserialize)]
struct RawReference {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    url: String,
    sha1: String,
}

#[derive(Deserialize)]
struct RawDownload {
    url: String,
    sha1: String,
    size: u64,
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
struct RawVersion {
    id: String,
    #[serde(rename = "javaVersion")]
    java_version: RawJava,
    downloads: RawDownloads,
    libraries: Vec<RawLibrary>,
}

#[derive(Deserialize)]
struct RawJava {
    #[serde(rename = "majorVersion")]
    major_version: u16,
}

#[derive(Deserialize)]
struct RawDownloads {
    client: RawDownload,
    server: Option<RawDownload>,
    client_mappings: Option<RawDownload>,
}

#[derive(Deserialize)]
struct RawLibrary {
    name: String,
    downloads: Option<RawLibraryDownloads>,
    #[serde(default)]
    rules: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawLibraryDownloads {
    artifact: Option<RawDownload>,
}

fn download(raw: RawDownload) -> Result<Download, ResolveError> {
    if !raw.url.starts_with("https://") {
        return Err(ResolveError::InsecureUrl(raw.url));
    }
    Ok(Download { checksum: Checksum::sha1(&raw.sha1)?, url: raw.url, size: raw.size })
}

pub fn parse_version_manifest(json: &[u8]) -> Result<Vec<VersionReference>, ResolveError> {
    let manifest: RawManifest = serde_json::from_slice(json).map_err(|error| ResolveError::InvalidMetadata(error.to_string()))?;
    manifest
        .versions
        .into_iter()
        .map(|version| {
            if !version.url.starts_with("https://") {
                return Err(ResolveError::InsecureUrl(version.url));
            }
            Ok(VersionReference { checksum: Checksum::sha1(&version.sha1)?, id: version.id, kind: version.kind, url: version.url })
        })
        .collect()
}

pub fn parse_version(json: &[u8]) -> Result<MinecraftVersion, ResolveError> {
    let raw: RawVersion = serde_json::from_slice(json).map_err(|error| ResolveError::InvalidMetadata(error.to_string()))?;
    let mut libraries = Vec::new();
    for library in raw.libraries {
        let is_native = library.name.split(':').nth(3).is_some_and(|classifier| classifier.starts_with("natives-"));
        if is_native || !library.rules.is_empty() {
            continue;
        }
        let Some(artifact) = library.downloads.and_then(|downloads| downloads.artifact) else { continue };
        let path = artifact.path.clone().ok_or_else(|| ResolveError::InvalidMetadata(format!("{} has no path", library.name)))?;
        libraries.push(Library { coordinate: Coordinate::parse(&library.name)?, path, download: download(artifact)? });
    }
    Ok(MinecraftVersion {
        id: raw.id,
        java_major: raw.java_version.major_version,
        client: download(raw.downloads.client)?,
        server: raw.downloads.server.map(download).transpose()?,
        client_mappings: raw.downloads.client_mappings.map(download).transpose()?,
        libraries,
    })
}
