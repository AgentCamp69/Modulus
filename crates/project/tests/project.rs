use modulus_project::{
    CONFIG_FILE, FabricSection, LayoutSection, MinecraftSection, ProjectConfig, ProjectError, ProjectSection, analyze,
    create_template, entrypoint_class_name, export_archive, import_archive, is_valid_package,
};

fn config() -> ProjectConfig {
    ProjectConfig {
        project: ProjectSection {
            name: "Example \"Quoted\" Mod".into(),
            mod_id: "example_mod".into(),
            version: "1.0.0".into(),
            package: "com.example.examplemod".into(),
        },
        minecraft: MinecraftSection { version: "1.21.1".into(), java: 21, yarn: None },
        fabric: FabricSection { loader: "0.20.1".into(), api: "0.116.18+1.21.1".into() },
        layout: LayoutSection::default(),
    }
}

#[test]
fn template_has_expected_layout_and_round_trips() {
    let files = create_template(&config()).unwrap_or_else(|e| panic!("{e}"));
    let paths: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(
        paths,
        [
            "modulus.toml",
            "src/main/java/com/example/examplemod/ExampleMod.java",
            "src/main/resources/assets/example_mod/lang/en_us.json",
            "src/main/resources/fabric.mod.json",
        ]
    );
    let layout = analyze(&files).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(layout.config, config());
    assert_eq!(layout.sources[0].path, "com/example/examplemod/ExampleMod.java");
    assert!(layout.sources[0].text.contains("LOGGER.info(\"Example \\\"Quoted\\\" Mod initialized\")"));
    let metadata = modulus_fabric_metadata::parse(&String::from_utf8_lossy(&files["src/main/resources/fabric.mod.json"]));
    let metadata = metadata.metadata.unwrap_or_else(|| panic!("{:?}", metadata.issues));
    assert_eq!(metadata.entrypoints[0].value, "com.example.examplemod.ExampleMod");
    let archive = export_archive(&files).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(import_archive(&archive).unwrap_or_else(|e| panic!("{e}")), files);
}

#[test]
fn rejects_invalid_configuration() {
    let mut bad = config();
    bad.project.package = "com.example.class".into();
    assert!(matches!(bad.validate(), Err(ProjectError::InvalidField { field: "project.package", .. })));
    let mut bad = config();
    bad.minecraft.java = 17;
    assert!(bad.validate().is_err());
    let mut bad = config();
    bad.layout.sources = "../outside".into();
    assert!(bad.validate().is_err());
    assert!(ProjectConfig::parse("[project]\nname = 'x'").is_err());
    assert!(ProjectConfig::parse(&format!("{}\nunknown = 1\n", config().to_toml().unwrap_or_default())).is_err());
}

#[test]
fn imports_archives_with_a_single_top_level_folder() {
    let mut files = create_template(&config()).unwrap_or_else(|e| panic!("{e}"));
    let nested: modulus_project::ProjectFiles = files.iter().map(|(path, bytes)| (format!("my-mod-main/{path}"), bytes.clone())).collect();
    let mut with_junk = nested.clone();
    with_junk.insert("my-mod-main/.git/config".into(), b"x".to_vec());
    with_junk.insert("__MACOSX/my-mod-main/._modulus.toml".into(), b"x".to_vec());
    let imported = import_archive(&export_archive(&with_junk).unwrap_or_default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(imported, files);
    files.remove(CONFIG_FILE);
    assert_eq!(import_archive(&export_archive(&files).unwrap_or_default()), Err(ProjectError::MissingConfig));
    assert!(import_archive(b"not a zip").is_err());
}

#[test]
fn names_and_packages() {
    assert_eq!(entrypoint_class_name("example_mod"), "ExampleMod");
    assert_eq!(entrypoint_class_name("cool-tools"), "CoolToolsMod");
    assert!(is_valid_package("dev.modulus.example"));
    assert!(!is_valid_package("dev..example"));
    assert!(!is_valid_package("1dev.example"));
    assert!(!is_valid_package("dev.int"));
}

#[test]
fn retargets_config_and_metadata() {
    let mut files = create_template(&config()).unwrap_or_else(|e| panic!("{e}"));
    let target = modulus_project::Target {
        minecraft: "26.1.2".into(),
        java: 25,
        loader: "0.20.1".into(),
        fabric_api: "0.155.3+26.1.2".into(),
        yarn: None,
    };
    let updated = modulus_project::retarget(&mut files, &target).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(updated.minecraft.java, 25);
    assert_eq!(analyze(&files).unwrap_or_else(|e| panic!("{e}")).config.fabric.api, "0.155.3+26.1.2");
    let metadata: serde_json::Value = serde_json::from_slice(&files["src/main/resources/fabric.mod.json"]).unwrap_or_default();
    assert_eq!(metadata["depends"]["minecraft"], "~26.1.2");
    assert_eq!(metadata["depends"]["java"], ">=25");
    assert_eq!(metadata["depends"]["fabric-api"], "*");
    assert_eq!(metadata["schemaVersion"], 1);
}
