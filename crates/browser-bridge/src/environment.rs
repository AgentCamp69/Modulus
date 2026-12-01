use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use modulus_environment::{AssemblyMonitor, DevelopmentEnvironment, EnvironmentInputs, LibraryStore, NamedMappings, VerifiedInput, assemble};
use modulus_resolver::{
    Checksum, Coordinate, FABRIC_MAVEN, LoaderRelease, MavenResolver, MinecraftVersion, Progress, Repository, parse_loader_versions,
    parse_version,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

use crate::engine::BuildMonitorHost;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TargetSelection {
    loader: String,
    fabric_api: String,
    yarn: Option<String>,
}

#[derive(Serialize)]
struct PendingPom {
    coordinate: String,
    urls: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RequiredLibrary {
    coordinate: String,
    path: String,
    sha1: String,
    size: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Download {
    id: String,
    url: String,
    checksum_url: Option<String>,
    sha1: Option<String>,
    sha256: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EnvironmentSummary {
    minecraft: String,
    java_release: u16,
    loader: String,
    fabric_api: Vec<String>,
    mappings: String,
    runtime_namespace: String,
    libraries: usize,
    minecraft_classes: usize,
    classpath_bytes: usize,
    class_path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EnvironmentTarget {
    pub minecraft: String,
    pub loader: String,
    pub fabric_api: String,
    pub yarn: Option<String>,
}

struct Pending {
    download: Download,
    coordinate: Coordinate,
    checksum: Option<Checksum>,
}

#[wasm_bindgen]
pub struct EnvironmentBuilder {
    version: MinecraftVersion,
    loader: LoaderRelease,
    mappings: NamedMappings,
    fabric_api: Coordinate,
    resolver: MavenResolver,
    fabric_modules: Option<Vec<Coordinate>>,
    store: LibraryStore,
    wanted: HashMap<String, usize>,
    downloads: BTreeMap<String, Pending>,
    provided: HashMap<String, VerifiedInput>,
    client_jar: Option<Arc<[u8]>>,
    client_mappings: Option<Arc<[u8]>>,
}

fn checksum_label(checksum: &Checksum) -> (Option<String>, Option<String>) {
    match checksum {
        Checksum::Sha1(hex) => (Some(hex.clone()), None),
        Checksum::Sha256(hex) => (None, Some(hex.clone())),
    }
}

fn maven_download(id: &str, coordinate: &Coordinate) -> Pending {
    let url = format!("{FABRIC_MAVEN}/{}", coordinate.path());
    Pending {
        download: Download { id: id.to_owned(), checksum_url: Some(format!("{url}.sha1")), url, sha1: None, sha256: None },
        coordinate: coordinate.clone(),
        checksum: None,
    }
}

#[wasm_bindgen]
impl EnvironmentBuilder {
    #[wasm_bindgen(constructor)]
    pub fn new(version_json: &[u8], loader_listing_json: &[u8], target_json: &str) -> Result<EnvironmentBuilder, JsError> {
        let target: TargetSelection = serde_json::from_str(target_json)?;
        let version = parse_version(version_json).map_err(|e| JsError::new(&e.to_string()))?;
        let loader = parse_loader_versions(loader_listing_json)
            .map_err(|e| JsError::new(&e.to_string()))?
            .into_iter()
            .find(|release| release.loader.version == target.loader)
            .ok_or_else(|| JsError::new(&format!("Fabric Loader {} is not available for Minecraft {}", target.loader, version.id)))?;
        let mappings = match target.yarn {
            Some(version) => NamedMappings::Yarn { version },
            None => NamedMappings::Mojang,
        };
        let fabric_api = Coordinate::parse(&format!("net.fabricmc.fabric-api:fabric-api:{}", target.fabric_api))
            .map_err(|e| JsError::new(&e.to_string()))?;
        let repository = Repository::new("fabric", FABRIC_MAVEN).map_err(|e| JsError::new(&e.to_string()))?;
        let wanted = version.libraries.iter().enumerate().filter_map(|(index, library)| match &library.download.checksum {
            Checksum::Sha1(sha1) => Some((sha1.clone(), index)),
            Checksum::Sha256(_) => None,
        }).collect();
        Ok(EnvironmentBuilder {
            version,
            loader,
            mappings,
            fabric_api,
            resolver: MavenResolver::new(vec![repository]),
            fabric_modules: None,
            store: LibraryStore::new(),
            wanted,
            downloads: BTreeMap::new(),
            provided: HashMap::new(),
            client_jar: None,
            client_mappings: None,
        })
    }

    #[wasm_bindgen(js_name = missingLibraries)]
    pub fn missing_libraries(&self) -> Result<String, JsError> {
        let missing: Vec<RequiredLibrary> = self
            .store
            .missing(&self.version)
            .into_iter()
            .map(|library| RequiredLibrary { coordinate: library.coordinate, path: library.path, sha1: library.sha1, size: library.size })
            .collect();
        Ok(serde_json::to_string(&missing)?)
    }

    #[wasm_bindgen(js_name = offerLibrary)]
    pub fn offer_library(&mut self, bytes: Vec<u8>) -> Option<String> {
        let wanted: HashMap<String, &modulus_resolver::Library> =
            self.wanted.iter().map(|(sha1, index)| (sha1.clone(), &self.version.libraries[*index])).collect();
        self.store.offer(bytes, &wanted)
    }

    #[wasm_bindgen(js_name = pendingPoms)]
    pub fn pending_poms(&mut self) -> Result<String, JsError> {
        if self.fabric_modules.is_some() {
            return Ok("[]".into());
        }
        match self.resolver.resolve(std::slice::from_ref(&self.fabric_api)).map_err(|e| JsError::new(&e.to_string()))? {
            Progress::NeedPoms(requests) => {
                let pending: Vec<PendingPom> =
                    requests.into_iter().map(|request| PendingPom { coordinate: request.coordinate.to_string(), urls: request.urls }).collect();
                Ok(serde_json::to_string(&pending)?)
            }
            Progress::Resolved(resolution) => {
                if let Some(conflict) = resolution.conflicts.first() {
                    return Err(JsError::new(&format!(
                        "Fabric API dependency conflict on {}: selected {}, also requested {:?}",
                        conflict.module, conflict.selected, conflict.rejected
                    )));
                }
                if let Some(missing) = resolution.missing_poms.first() {
                    return Err(JsError::new(&format!("{missing} was not found on Fabric Maven")));
                }
                self.fabric_modules = Some(
                    resolution
                        .artifacts
                        .into_iter()
                        .filter(|artifact| artifact.packaging != "pom" && artifact.coordinate != self.fabric_api)
                        .map(|artifact| artifact.coordinate)
                        .collect(),
                );
                self.plan_downloads();
                Ok("[]".into())
            }
        }
    }

    #[wasm_bindgen(js_name = providePom)]
    pub fn provide_pom(&mut self, coordinate: &str, bytes: Option<Vec<u8>>) -> Result<(), JsError> {
        let coordinate = Coordinate::parse(coordinate).map_err(|e| JsError::new(&e.to_string()))?;
        self.resolver.provide_pom(&coordinate, bytes.as_deref()).map_err(|e| JsError::new(&e.to_string()))
    }

    pub fn downloads(&self) -> Result<String, JsError> {
        let pending: Vec<&Download> =
            self.downloads.values().filter(|pending| !self.provided.contains_key(&pending.download.id)).map(|p| &p.download).collect();
        Ok(serde_json::to_string(&pending)?)
    }

    #[wasm_bindgen(js_name = provideDownload)]
    pub fn provide_download(&mut self, id: &str, bytes: Vec<u8>, checksum_file: Option<String>) -> Result<(), JsError> {
        let pending = self.downloads.get(id).ok_or_else(|| JsError::new(&format!("unknown download {id}")))?;
        let checksum = match (&pending.checksum, checksum_file) {
            (Some(checksum), _) => checksum.clone(),
            (None, Some(text)) => Checksum::from_checksum_file(&text, 40).map_err(|e| JsError::new(&e.to_string()))?,
            (None, None) => return Err(JsError::new(&format!("{id} needs its checksum file"))),
        };
        checksum.verify(id, &bytes).map_err(|e| JsError::new(&e.to_string()))?;
        let bytes: Arc<[u8]> = Arc::from(bytes);
        match id {
            "minecraft:client" => self.client_jar = Some(bytes.clone()),
            "minecraft:client-mappings" => self.client_mappings = Some(bytes.clone()),
            _ => {}
        }
        self.provided.insert(id.to_owned(), VerifiedInput { coordinate: pending.coordinate.clone(), checksum, bytes });
        Ok(())
    }

    fn plan_downloads(&mut self) {
        let mut add = |pending: Pending| {
            self.downloads.insert(pending.download.id.clone(), pending);
        };
        let client_coordinate = Coordinate::parse(&format!("net.minecraft:client:{}", self.version.id)).ok();
        if let Some(coordinate) = client_coordinate.clone() {
            let (sha1, sha256) = checksum_label(&self.version.client.checksum);
            add(Pending {
                download: Download { id: "minecraft:client".into(), url: self.version.client.url.clone(), checksum_url: None, sha1, sha256 },
                coordinate,
                checksum: Some(self.version.client.checksum.clone()),
            });
        }
        if let (NamedMappings::Mojang, true, Some(mappings), Some(coordinate)) =
            (&self.mappings, self.loader.has_intermediary(), &self.version.client_mappings, client_coordinate)
        {
            let (sha1, sha256) = checksum_label(&mappings.checksum);
            add(Pending {
                download: Download { id: "minecraft:client-mappings".into(), url: mappings.url.clone(), checksum_url: None, sha1, sha256 },
                coordinate,
                checksum: Some(mappings.checksum.clone()),
            });
        }
        if self.loader.has_intermediary() {
            let mut intermediary = self.loader.intermediary.clone();
            intermediary.classifier = Some("v2".into());
            add(maven_download("fabric:intermediary", &intermediary));
        }
        if let NamedMappings::Yarn { version } = &self.mappings
            && let Ok(yarn) = Coordinate::parse(&format!("net.fabricmc:yarn:{version}:v2"))
        {
            add(maven_download("fabric:yarn", &yarn));
        }
        add(maven_download("fabric:loader", &self.loader.loader.clone()));
        for library in self.loader.libraries.clone() {
            let (sha1, sha256) = library.checksum.as_ref().map(checksum_label).unwrap_or((None, None));
            let checksum_url = library.checksum.is_none().then(|| format!("{}.sha1", library.url));
            add(Pending {
                download: Download { id: format!("loader-library:{}", library.coordinate), url: library.url.clone(), checksum_url, sha1, sha256 },
                coordinate: library.coordinate.clone(),
                checksum: library.checksum.clone(),
            });
        }
        for module in self.fabric_modules.clone().unwrap_or_default() {
            add(maven_download(&format!("fabric-api:{module}"), &module));
        }
    }

    pub(crate) fn target(&self) -> EnvironmentTarget {
        EnvironmentTarget {
            minecraft: self.version.id.clone(),
            loader: self.loader.loader.version.clone(),
            fabric_api: self.fabric_api.version.clone(),
            yarn: match &self.mappings {
                NamedMappings::Yarn { version } => Some(version.clone()),
                NamedMappings::Mojang => None,
            },
        }
    }

    pub(crate) fn assemble(self, monitor: &BuildMonitorHost) -> Result<(DevelopmentEnvironment, String), JsError> {
        if self.fabric_modules.is_none() {
            return Err(JsError::new("Fabric API has not been resolved yet"));
        }
        if let Some(missing) = self.downloads.keys().find(|id| !self.provided.contains_key(*id)) {
            return Err(JsError::new(&format!("{missing} has not been downloaded")));
        }
        let take = |prefix: &str| -> Vec<VerifiedInput> {
            self.provided.iter().filter(|(id, _)| id.starts_with(prefix)).map(|(_, input)| input.clone()).collect::<Vec<_>>()
        };
        let mut fabric_api = take("fabric-api:");
        fabric_api.sort_by(|a, b| a.coordinate.cmp(&b.coordinate));
        let mut loader_libraries = take("loader-library:");
        loader_libraries.sort_by(|a, b| a.coordinate.cmp(&b.coordinate));
        let inputs = EnvironmentInputs {
            version: &self.version,
            loader: &self.loader,
            mappings: self.mappings.clone(),
            client_jar: self.client_jar.clone().ok_or_else(|| JsError::new("Minecraft client JAR missing"))?,
            client_mappings: self.client_mappings.clone(),
            intermediary: self.provided.get("fabric:intermediary").cloned(),
            yarn: self.provided.get("fabric:yarn").cloned(),
            loader_jar: self.provided.get("fabric:loader").cloned().ok_or_else(|| JsError::new("Fabric Loader JAR missing"))?,
            loader_libraries,
            fabric_api,
            libraries: &self.store,
        };
        let mut progress = AssemblyProgress { host: monitor, index: 0 };
        let environment = assemble(inputs, &mut progress).map_err(|e| JsError::new(&e.to_string()))?;
        let report = &environment.report;
        let summary = EnvironmentSummary {
            minecraft: report.minecraft.clone(),
            java_release: report.java_release,
            loader: report.loader.clone(),
            fabric_api: report.fabric_api.clone(),
            mappings: report.mappings.clone(),
            runtime_namespace: report.runtime_namespace.clone(),
            libraries: report.libraries,
            minecraft_classes: report.minecraft_classes,
            classpath_bytes: report.classpath_bytes,
            class_path: environment.class_path.iter().map(|archive| archive.id.clone()).collect(),
        };
        let summary = serde_json::to_string(&summary)?;
        Ok((environment, summary))
    }
}

const ASSEMBLY_STEPS: usize = 5;

struct AssemblyProgress<'a> {
    host: &'a BuildMonitorHost,
    index: usize,
}

impl AssemblyMonitor for AssemblyProgress<'_> {
    fn step(&mut self, label: &str) {
        self.host.stage_started(label, self.index, ASSEMBLY_STEPS);
        self.index += 1;
    }

    fn is_cancelled(&self) -> bool {
        self.host.is_cancelled()
    }
}
