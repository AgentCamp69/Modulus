use modulus_build_validator::{Expectations, Severity, ValidationReport, validate_mod_jar};
use modulus_jar_builder::{JarBuildError, JarContents};

const EXAMPLE_MOD: &[u8] = include_bytes!("fixtures/ExampleMod.class");
const SHAPES: &[u8] = include_bytes!("../../classfile/tests/fixtures/Shapes.class");

fn metadata(entrypoint: &str, extra: &str) -> Vec<u8> {
    format!(
        r#"{{"schemaVersion": 1, "id": "modulus_example", "version": "1.0.0",
            "entrypoints": {{"main": ["{entrypoint}"]}}{extra},
            "depends": {{"fabricloader": ">=0.16.0", "java": ">=21"}}}}"#
    )
    .into_bytes()
}

fn example_jar(entrypoint: &str, extra: &str) -> Vec<u8> {
    let mut contents = JarContents::new();
    let steps = [
        contents.add_class("com/example/modulus/ExampleMod.class", EXAMPLE_MOD.to_vec()),
        contents.add_class("demo/Shapes.class", SHAPES.to_vec()),
        contents.add_resource("fabric.mod.json", metadata(entrypoint, extra)),
        contents.add_resource("assets/modulus_example/lang/en_us.json", b"{}".to_vec()),
    ];
    for step in steps {
        step.unwrap_or_else(|error| panic!("{error}"));
    }
    contents.set_manifest_attribute("Fabric-Minecraft-Version", "1.21.1");
    contents.build().unwrap_or_else(|error| panic!("{error}"))
}

fn validate(jar: &[u8], release: u16) -> ValidationReport {
    let required = ["com.example.modulus.ExampleMod"];
    validate_mod_jar(jar, &Expectations { java_release: release, mod_id: Some("modulus_example"), required_classes: &required, forbidden_classes: None })
}

fn locations(report: &ValidationReport, severity: Severity) -> Vec<String> {
    report.findings.iter().filter(|f| f.severity == severity).map(|f| format!("{} | {}", f.location, f.message)).collect()
}

#[test]
fn valid_mod_jar_passes() {
    let report = validate(&example_jar("com.example.modulus.ExampleMod", ""), 21);
    assert!(report.passed(), "{:?}", report.findings);
    assert!(report.findings.is_empty(), "{:?}", report.findings);
    assert_eq!(report.class_count, 2);
    assert_eq!(report.resource_count, 3);
    assert_eq!(report.metadata.map(|m| m.id).as_deref(), Some("modulus_example"));
}

#[test]
fn jar_layout_is_deterministic_and_ordered() {
    let jar = example_jar("com.example.modulus.ExampleMod", "");
    assert_eq!(jar, example_jar("com.example.modulus.ExampleMod", ""));
    let reader = modulus_archive::ArchiveReader::new(&jar, modulus_archive::ReadLimits::UNTRUSTED_PROJECT)
        .unwrap_or_else(|error| panic!("{error}"));
    let names: Vec<&str> = reader.entries().iter().map(|e| e.path.as_str()).collect();
    assert_eq!(&names[..3], ["META-INF/", "META-INF/MANIFEST.MF", "fabric.mod.json"]);
    assert!(names.contains(&"com/example/modulus/"));
    let manifest = reader.read(&reader.entries()[1]).unwrap_or_default();
    assert_eq!(manifest, b"Manifest-Version: 1.0\r\nCreated-By: MODULUS\r\nFabric-Minecraft-Version: 1.21.1\r\n\r\n");
}

#[test]
fn entrypoint_must_implement_initializer() {
    let report = validate(&example_jar("demo.Shapes", ""), 21);
    assert!(!report.passed());
    assert_eq!(
        locations(&report, Severity::Error),
        ["fabric.mod.json: entrypoints.main | demo.Shapes does not implement net/fabricmc/api/ModInitializer"]
    );
}

#[test]
fn missing_entrypoint_and_mixin_config_are_errors() {
    let report = validate(&example_jar("com.example.Missing", r#", "mixins": ["modulus_example.mixins.json"]"#), 21);
    let errors = locations(&report, Severity::Error);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].starts_with("fabric.mod.json: entrypoints.main"));
    assert!(errors[1].starts_with("fabric.mod.json: mixins[0]"));
}

#[test]
fn class_versions_are_checked_against_target() {
    let jar = example_jar("com.example.modulus.ExampleMod", "");
    let older_target = validate(&jar, 17);
    assert_eq!(locations(&older_target, Severity::Error).len(), 2);
    let newer_target = validate(&jar, 25);
    assert!(newer_target.passed());
    assert_eq!(locations(&newer_target, Severity::Warning).len(), 2);
}

#[test]
fn rejects_wrong_mod_id_and_non_jar_input() {
    let jar = example_jar("com.example.modulus.ExampleMod", "");
    let report = validate_mod_jar(&jar, &Expectations { java_release: 21, mod_id: Some("other"), required_classes: &[], forbidden_classes: None });
    assert_eq!(locations(&report, Severity::Error), ["fabric.mod.json: id | is \"modulus_example\", project declares \"other\""]);
    assert!(!validate(b"not a jar", 21).passed());
}

#[test]
fn builder_rejects_unsafe_or_conflicting_inputs() {
    let mut contents = JarContents::new();
    assert!(matches!(contents.add_resource("META-INF/MANIFEST.MF", Vec::new()), Err(JarBuildError::ReservedPath(_))));
    assert!(matches!(contents.add_resource("META-INF/CERT.SF", Vec::new()), Err(JarBuildError::ReservedPath(_))));
    assert!(matches!(contents.add_resource("../escape.txt", Vec::new()), Err(JarBuildError::Archive(_))));
    assert!(matches!(contents.add_class("com/example/Readme.txt", Vec::new()), Err(JarBuildError::Archive(_))));
    assert!(contents.add_class("a/B.class", SHAPES.to_vec()).is_ok());
    assert!(matches!(contents.add_resource("a/B.class", Vec::new()), Err(JarBuildError::Conflict(_))));
    assert_eq!(contents.build(), Err(JarBuildError::MissingFabricMetadata));
}
