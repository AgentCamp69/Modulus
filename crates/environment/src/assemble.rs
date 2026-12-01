use std::collections::HashSet;
use std::sync::Arc;

use modulus_archive::{ArchiveReader, ReadLimits};
use modulus_java_toolchain::ClassPathArchive;
use modulus_mappings::{MappingTree, parse_proguard, parse_tiny_v2};
use modulus_remapper::{ClassOutput, MemberResolver, OutputMapping, Remapping, hierarchy_of, remap_jar};
use modulus_resolver::{Checksum, Coordinate, LoaderRelease, MinecraftVersion};

use crate::{EnvironmentError, LibraryStore};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamedMappings {
    Mojang,
    Yarn { version: String },
}

#[derive(Debug, Clone)]
pub struct VerifiedInput {
    pub coordinate: Coordinate,
    pub checksum: Checksum,
    pub bytes: Arc<[u8]>,
}

impl VerifiedInput {
    fn verify(&self) -> Result<(), EnvironmentError> {
        self.checksum.verify(&self.coordinate.to_string(), &self.bytes).map_err(EnvironmentError::from)
    }
}

pub struct EnvironmentInputs<'a> {
    pub version: &'a MinecraftVersion,
    pub loader: &'a LoaderRelease,
    pub mappings: NamedMappings,
    pub client_jar: Arc<[u8]>,
    pub client_mappings: Option<Arc<[u8]>>,
    pub intermediary: Option<VerifiedInput>,
    pub yarn: Option<VerifiedInput>,
    pub loader_jar: VerifiedInput,
    pub loader_libraries: Vec<VerifiedInput>,
    pub fabric_api: Vec<VerifiedInput>,
    pub libraries: &'a LibraryStore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeNamespace {
    Intermediary,
    Official,
}

#[derive(Debug, Clone, Default)]
pub struct EnvironmentReport {
    pub minecraft: String,
    pub java_release: u16,
    pub loader: String,
    pub fabric_api: Vec<String>,
    pub mappings: String,
    pub runtime_namespace: String,
    pub libraries: usize,
    pub minecraft_classes: usize,
    pub classpath_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct DevelopmentEnvironment {
    pub runtime_namespace: RuntimeNamespace,
    pub class_path: Vec<ClassPathArchive>,
    pub output: Option<OutputMapping>,
    pub report: EnvironmentReport,
}

pub trait AssemblyMonitor {
    fn step(&mut self, label: &str);

    fn is_cancelled(&self) -> bool;
}

fn checkpoint(monitor: &mut dyn AssemblyMonitor, label: &str) -> Result<(), EnvironmentError> {
    if monitor.is_cancelled() {
        return Err(EnvironmentError::Cancelled);
    }
    monitor.step(label);
    Ok(())
}

fn tiny_from_jar(input: &VerifiedInput) -> Result<MappingTree, EnvironmentError> {
    let reader = ArchiveReader::new(&input.bytes, ReadLimits::DEPENDENCY).map_err(|e| EnvironmentError::Remap(e.into()))?;
    let entry = reader
        .find("mappings/mappings.tiny")
        .ok_or_else(|| EnvironmentError::Unsupported(format!("{} has no mappings/mappings.tiny", input.coordinate)))?;
    let bytes = reader.read(entry).map_err(|e| EnvironmentError::Remap(e.into()))?;
    let text = String::from_utf8(bytes).map_err(|_| EnvironmentError::Unsupported(format!("{} is not UTF-8", input.coordinate)))?;
    Ok(parse_tiny_v2(&text)?)
}

fn stub(id: String, jar: &[u8], resolver: &mut MemberResolver<'_>) -> Result<(ClassPathArchive, usize), EnvironmentError> {
    let remapped = remap_jar(jar, resolver, None, ClassOutput::ApiStubs)?;
    Ok((ClassPathArchive { id, bytes: Arc::from(remapped.bytes) }, remapped.classes))
}

pub fn assemble(inputs: EnvironmentInputs<'_>, monitor: &mut dyn AssemblyMonitor) -> Result<DevelopmentEnvironment, EnvironmentError> {
    let version = inputs.version;
    checkpoint(monitor, "verify")?;
    version.client.checksum.verify("client.jar", &inputs.client_jar)?;
    inputs.loader_jar.verify()?;
    for input in inputs.loader_libraries.iter().chain(&inputs.fabric_api).chain(&inputs.intermediary).chain(&inputs.yarn) {
        input.verify()?;
    }
    let missing = inputs.libraries.missing(version);
    if !missing.is_empty() {
        return Err(EnvironmentError::MissingLibraries(missing));
    }

    let obfuscated = inputs.loader.has_intermediary();
    let (tree, mappings_label) = if obfuscated {
        checkpoint(monitor, "mappings")?;
        let intermediary = inputs.intermediary.as_ref().ok_or_else(|| EnvironmentError::MissingArtifact("intermediary mappings".into()))?;
        let mut tree = tiny_from_jar(intermediary)?;
        let label = match &inputs.mappings {
            NamedMappings::Mojang => {
                let bytes = inputs.client_mappings.as_ref().ok_or_else(|| EnvironmentError::MissingArtifact("Mojang client mappings".into()))?;
                let download = version.client_mappings.as_ref().ok_or_else(|| EnvironmentError::Unsupported(format!("{} publishes no Mojang mappings", version.id)))?;
                download.checksum.verify("client_mappings.txt", bytes)?;
                let text = std::str::from_utf8(bytes).map_err(|_| EnvironmentError::Unsupported("Mojang mappings are not UTF-8".into()))?;
                tree.merge(&parse_proguard(text, "official", "named")?)?;
                format!("Mojang official mappings for {} (via {})", version.id, intermediary.coordinate)
            }
            NamedMappings::Yarn { version: yarn_version } => {
                let yarn = inputs.yarn.as_ref().ok_or_else(|| EnvironmentError::MissingArtifact(format!("Yarn {yarn_version}")))?;
                tree.merge(&tiny_from_jar(yarn)?)?;
                format!("Yarn {} (via {})", yarn.coordinate, intermediary.coordinate)
            }
        };
        let duplicates = tree.duplicate_names();
        if !duplicates.is_empty() {
            return Err(EnvironmentError::Unsupported(format!("mapping conflicts: {}", duplicates.join("; "))));
        }
        (Some(tree), label)
    } else {
        if inputs.mappings != NamedMappings::Mojang {
            return Err(EnvironmentError::Unsupported(format!("{} is unobfuscated; only Mojang names are available", version.id)));
        }
        (None, format!("none: {} ships unobfuscated with Mojang names", version.id))
    };

    let mut class_path = Vec::new();
    let mut output = None;
    let minecraft_classes;
    checkpoint(monitor, "minecraft")?;
    let official_hierarchy = hierarchy_of(&[&inputs.client_jar])?;
    match &tree {
        Some(tree) => {
            let to_named = Remapping::between(tree, "official", "named")?;
            let mut resolver = MemberResolver::new(&to_named, &official_hierarchy);
            let (archive, classes) = stub(format!("net.minecraft:minecraft:{}:named", version.id), &inputs.client_jar, &mut resolver)?;
            minecraft_classes = classes;
            let named_minecraft = archive.bytes.clone();
            class_path.push(archive);

            checkpoint(monitor, "fabric-api")?;
            let official_to_intermediary = Remapping::between(tree, "official", "intermediary")?;
            let intermediary_to_named = Remapping::between(tree, "intermediary", "named")?;
            let mut intermediary_hierarchy = official_hierarchy.renamed(&official_to_intermediary);
            for module in &inputs.fabric_api {
                intermediary_hierarchy.add_jar(&module.bytes)?;
            }
            let mut named_jars: Vec<Arc<[u8]>> = vec![named_minecraft];
            for module in &inputs.fabric_api {
                let mut resolver = MemberResolver::new(&intermediary_to_named, &intermediary_hierarchy);
                let (archive, _) = stub(format!("{}:named", module.coordinate), &module.bytes, &mut resolver)?;
                named_jars.push(archive.bytes.clone());
                class_path.push(archive);
            }
            let named_hierarchy = hierarchy_of(&named_jars.iter().map(|jar| jar.as_ref()).collect::<Vec<_>>())?;
            output = Some(OutputMapping {
                remapping: Arc::new(Remapping::between(tree, "named", "intermediary")?),
                hierarchy: Arc::new(named_hierarchy),
            });
        }
        None => {
            let identity = Remapping::default();
            let mut resolver = MemberResolver::new(&identity, &official_hierarchy);
            let (archive, classes) = stub(format!("net.minecraft:minecraft:{}", version.id), &inputs.client_jar, &mut resolver)?;
            minecraft_classes = classes;
            class_path.push(archive);
            checkpoint(monitor, "fabric-api")?;
            for module in &inputs.fabric_api {
                class_path.push(ClassPathArchive { id: module.coordinate.to_string(), bytes: module.bytes.clone() });
            }
        }
    }

    checkpoint(monitor, "libraries")?;
    let mut seen = HashSet::new();
    for library in &version.libraries {
        if let Some(bytes) = inputs.libraries.get(library)
            && seen.insert(library.coordinate.module())
        {
            class_path.push(ClassPathArchive { id: library.coordinate.to_string(), bytes: bytes.clone() });
        }
    }
    class_path.push(ClassPathArchive { id: inputs.loader_jar.coordinate.to_string(), bytes: inputs.loader_jar.bytes.clone() });
    for library in &inputs.loader_libraries {
        if seen.insert(library.coordinate.module()) {
            class_path.push(ClassPathArchive { id: library.coordinate.to_string(), bytes: library.bytes.clone() });
        }
    }

    let report = EnvironmentReport {
        minecraft: version.id.clone(),
        java_release: version.java_major,
        loader: inputs.loader.loader.to_string(),
        fabric_api: inputs.fabric_api.iter().map(|module| module.coordinate.to_string()).collect(),
        mappings: mappings_label,
        runtime_namespace: if obfuscated { "intermediary".into() } else { "official (Mojang names)".into() },
        libraries: seen.len(),
        minecraft_classes,
        classpath_bytes: class_path.iter().map(|archive| archive.bytes.len()).sum(),
    };
    Ok(DevelopmentEnvironment {
        runtime_namespace: if obfuscated { RuntimeNamespace::Intermediary } else { RuntimeNamespace::Official },
        class_path,
        output,
        report,
    })
}
