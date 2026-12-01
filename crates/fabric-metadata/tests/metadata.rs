use std::collections::HashMap;

use modulus_archive::{ArchiveReader, ReadLimits};
use modulus_fabric_metadata::{
    Dependency, DependencyKind, Entrypoint, Environment, IssueSeverity, MetadataIssue, ModContents, ModMetadata,
    check_references, parse,
};

const EXAMPLE: &str = r#"{
  "schemaVersion": 1,
  "id": "modulus_example",
  "version": "1.0.0+1.21.1",
  "name": "Example",
  "authors": ["Someone", {"name": "Other", "contact": {"homepage": "https://example.com"}}],
  "license": ["MIT", "Apache-2.0"],
  "icon": {"64": "assets/modulus_example/icon64.png", "128": "assets/modulus_example/icon.png"},
  "environment": "*",
  "entrypoints": {
    "main": ["com.example.ExampleMod"],
    "client": [{"value": "com.example.client.ExampleClient::init"}],
    "fabric-datagen": [{"adapter": "kotlin", "value": "com.example.DataGen"}]
  },
  "mixins": ["modulus_example.mixins.json", {"config": "modulus_example.client.mixins.json", "environment": "client"}],
  "accessWidener": "modulus_example.accesswidener",
  "depends": {"fabricloader": ">=0.16.0", "minecraft": "~1.21.1", "java": ">=21", "fabric-api": "*"},
  "suggests": {"modmenu": ["^11.0.0", ">=12"]},
  "custom": {"modulus_example:anything": [1, 2, 3]}
}"#;

fn errors(issues: &[MetadataIssue]) -> Vec<&str> {
    issues.iter().filter(|i| i.severity == IssueSeverity::Error).map(|i| i.location.as_str()).collect()
}

fn parse_ok(json: &str) -> ModMetadata {
    let outcome = parse(json);
    outcome.metadata.unwrap_or_else(|| panic!("{:?}", outcome.issues))
}

#[test]
fn parses_full_example() {
    let metadata = parse_ok(EXAMPLE);
    assert_eq!(metadata.id, "modulus_example");
    assert_eq!(metadata.authors, ["Someone", "Other"]);
    assert_eq!(metadata.license.as_deref(), Some("MIT AND Apache-2.0"));
    assert_eq!(metadata.icons.len(), 2);
    assert_eq!(metadata.entrypoints.len(), 3);
    assert_eq!(metadata.entrypoints[1].class_name(), "com.example.client.ExampleClient");
    assert_eq!(metadata.mixins[1].environment, Some(Environment::Client));
    assert_eq!(metadata.dependencies.len(), 5);
    assert_eq!(metadata.dependencies[4].any_of, ["^11.0.0", ">=12"]);
}

#[test]
fn reports_each_violation_with_location() {
    let json = r#"{
      "schemaVersion": 1,
      "id": "Bad-Id",
      "version": "",
      "environment": "both",
      "entrypoints": {"main": ["not a class", 5]},
      "mixins": [{"environment": "client"}],
      "depends": {"minecraft": ">="},
      "provides": ["X"]
    }"#;
    let outcome = parse(json);
    assert!(outcome.metadata.is_none());
    assert_eq!(
        errors(&outcome.issues),
        ["id", "version", "environment", "entrypoints.main[0]", "entrypoints.main[1]", "mixins[0]", "depends.minecraft", "provides[0]"]
    );
}

#[test]
fn rejects_missing_or_legacy_schema_and_bad_json() {
    assert_eq!(errors(&parse(r#"{"id": "abc", "version": "1.0.0"}"#).issues), ["schemaVersion"]);
    assert_eq!(errors(&parse(r#"{"schemaVersion": 2, "id": "abc", "version": "1"}"#).issues), ["schemaVersion"]);
    assert!(parse("{ not json").metadata.is_none());
    assert!(parse("[]").metadata.is_none());
}

#[test]
fn warns_about_non_semver_versions() {
    let outcome = parse(r#"{"schemaVersion": 1, "id": "abc", "version": "beta-build"}"#);
    assert!(outcome.metadata.is_some());
    assert_eq!(outcome.issues.len(), 1);
    assert_eq!(outcome.issues[0].severity, IssueSeverity::Warning);
}

#[test]
fn mod_id_rules_match_loader() {
    use modulus_fabric_metadata::is_valid_mod_id;
    assert!(is_valid_mod_id("ab"));
    assert!(is_valid_mod_id(&format!("a{}", "b".repeat(63))));
    assert!(!is_valid_mod_id("a"));
    assert!(!is_valid_mod_id(&format!("a{}", "b".repeat(64))));
    assert!(!is_valid_mod_id("1abc"));
    assert!(!is_valid_mod_id("abc.def"));
}

#[test]
fn generated_metadata_round_trips() {
    let mut metadata = ModMetadata::new("modulus_example", "1.0.0");
    metadata.name = Some("Example".into());
    metadata.entrypoints.push(Entrypoint { kind: "main".into(), value: "com.example.ExampleMod".into(), adapter: None });
    metadata.dependencies.push(Dependency { kind: DependencyKind::Depends, mod_id: "minecraft".into(), any_of: vec!["~1.21.1".into()] });
    let json = metadata.to_json();
    assert!(json.starts_with("{\n  \"schemaVersion\": 1,\n  \"id\": \"modulus_example\""));
    assert_eq!(parse_ok(&json), metadata);
}

struct Files(HashMap<String, Vec<u8>>);

impl ModContents for Files {
    fn contains(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
}

#[test]
fn checks_references_against_contents() {
    let metadata = parse_ok(EXAMPLE);
    let mut files = Files(HashMap::new());
    files.0.insert("com/example/ExampleMod.class".into(), Vec::new());
    files.0.insert("modulus_example.mixins.json".into(), br#"{"package": "com.example.mixin", "mixins": ["MinecraftMixin"], "client": ["screen.TitleMixin"], "refmap": "modulus_example-refmap.json"}"#.to_vec());
    files.0.insert("com/example/mixin/MinecraftMixin.class".into(), Vec::new());
    files.0.insert("assets/modulus_example/icon.png".into(), Vec::new());
    let locations: Vec<String> = check_references(&metadata, &files).into_iter().map(|i| i.location).collect();
    assert_eq!(
        locations,
        [
            "entrypoints.client",
            "modulus_example.mixins.json: client[0]",
            "modulus_example.mixins.json: refmap",
            "mixins[1]",
            "accessWidener",
            "icon",
        ]
    );
}

struct Jar<'a>(ArchiveReader<'a>);

impl ModContents for Jar<'_> {
    fn contains(&self, path: &str) -> bool {
        self.0.find(path).is_some()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.find(path).and_then(|entry| self.0.read(entry).ok())
    }
}

#[test]
#[ignore = "needs MODULUS_JAR_CORPUS pointing at a directory of Fabric mod jars"]
fn validates_real_mod_jars() {
    let root = std::env::var("MODULUS_JAR_CORPUS").unwrap_or_default();
    let mut checked = 0;
    for entry in std::fs::read_dir(&root).unwrap_or_else(|error| panic!("{root}: {error}")).flatten() {
        let bytes = std::fs::read(entry.path()).unwrap_or_default();
        let Ok(reader) = ArchiveReader::new(&bytes, ReadLimits::DEPENDENCY) else { continue };
        let jar = Jar(reader);
        let Some(json) = jar.read("fabric.mod.json") else { continue };
        let outcome = parse(&String::from_utf8_lossy(&json));
        let metadata = outcome.metadata.unwrap_or_else(|| panic!("{}: {:?}", entry.path().display(), outcome.issues));
        let problems = check_references(&metadata, &jar);
        println!("{} {}: {} warnings, {} reference problems", metadata.id, metadata.version, outcome.issues.len(), problems.len());
        for problem in &problems {
            println!("    {problem}");
        }
        checked += 1;
    }
    assert!(checked > 0);
}
