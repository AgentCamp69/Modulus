use std::path::PathBuf;

use modulus_resolver::{parse_loader_versions, parse_version, parse_version_manifest};

fn artifact(path: &str) -> Vec<u8> {
    let root = PathBuf::from(std::env::var("MODULUS_MAPPING_ARTIFACTS").unwrap_or_default());
    std::fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS with Mojang and Fabric Meta JSON"]
fn parses_real_metadata() {
    let versions = parse_version_manifest(&artifact("version_manifest_v2.json")).unwrap_or_else(|e| panic!("{e}"));
    let reference = versions.iter().find(|v| v.id == "1.21.1").unwrap_or_else(|| panic!("1.21.1 missing"));
    let version_json = artifact("1.21.1/version.json");
    reference.checksum.verify("1.21.1.json", &version_json).unwrap_or_else(|e| panic!("{e}"));
    for id in ["1.21.1", "1.21.11", "26.1.2"] {
        let version = parse_version(&artifact(&format!("{id}/version.json"))).unwrap_or_else(|e| panic!("{e}"));
        let client = artifact(&format!("{id}/client.jar"));
        version.client.checksum.verify("client.jar", &client).unwrap_or_else(|e| panic!("{e}"));
        let loaders = parse_loader_versions(&artifact(&format!("{id}/fabric-loaders.json"))).unwrap_or_else(|e| panic!("{e}"));
        let latest = loaders.iter().find(|release| release.stable).unwrap_or_else(|| panic!("no stable loader"));
        println!(
            "{id}: java {}, {} compile libraries, mappings {}, loader {} with {} libraries, intermediary {} (present: {})",
            version.java_major,
            version.libraries.len(),
            version.client_mappings.is_some(),
            latest.loader.version,
            latest.libraries.len(),
            latest.intermediary,
            latest.has_intermediary()
        );
        assert!(version.libraries.iter().all(|library| !library.coordinate.classifier.as_deref().unwrap_or("").starts_with("natives")));
    }
}
