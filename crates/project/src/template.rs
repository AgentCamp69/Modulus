use modulus_fabric_metadata::{Dependency, DependencyKind, Entrypoint, ModMetadata};

use crate::{CONFIG_FILE, ProjectConfig, ProjectError, ProjectFiles};

pub fn entrypoint_class_name(mod_id: &str) -> String {
    let mut name: String = mod_id
        .split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            chars.next().map(|first| first.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
        })
        .collect();
    if !name.ends_with("Mod") {
        name.push_str("Mod");
    }
    name
}

fn java_string(text: &str) -> String {
    text.chars()
        .flat_map(|c| match c {
            '"' => vec!['\\', '"'],
            '\\' => vec!['\\', '\\'],
            c if c.is_control() => vec![' '],
            c => vec![c],
        })
        .collect()
}

pub fn create_template(config: &ProjectConfig) -> Result<ProjectFiles, ProjectError> {
    config.validate()?;
    let class_name = entrypoint_class_name(&config.project.mod_id);
    let package = &config.project.package;
    let entrypoint = format!("{package}.{class_name}");
    let java = format!(
        "package {package};\n\nimport net.fabricmc.api.ModInitializer;\nimport org.slf4j.Logger;\nimport org.slf4j.LoggerFactory;\n\npublic final class {class_name} implements ModInitializer {{\n    public static final String MOD_ID = \"{mod_id}\";\n    public static final Logger LOGGER = LoggerFactory.getLogger(MOD_ID);\n\n    @Override\n    public void onInitialize() {{\n        LOGGER.info(\"{name} initialized\");\n    }}\n}}\n",
        mod_id = config.project.mod_id,
        name = java_string(&config.project.name),
    );

    let mut metadata = ModMetadata::new(config.project.mod_id.clone(), config.project.version.clone());
    metadata.name = Some(config.project.name.clone());
    metadata.entrypoints.push(Entrypoint { kind: "main".into(), value: entrypoint, adapter: None });
    let depends = [
        ("fabricloader", format!(">={}", config.fabric.loader)),
        ("minecraft", format!("~{}", config.minecraft.version)),
        ("java", format!(">={}", config.minecraft.java)),
        ("fabric-api", "*".to_owned()),
    ];
    for (mod_id, range) in depends {
        metadata.dependencies.push(Dependency { kind: DependencyKind::Depends, mod_id: mod_id.into(), any_of: vec![range] });
    }

    let mut files = ProjectFiles::new();
    files.insert(CONFIG_FILE.into(), config.to_toml()?.into_bytes());
    files.insert(
        format!("{}/{}/{class_name}.java", config.layout.sources, package.replace('.', "/")),
        java.into_bytes(),
    );
    files.insert(format!("{}/fabric.mod.json", config.layout.resources), metadata.to_json().into_bytes());
    files.insert(
        format!("{}/assets/{}/lang/en_us.json", config.layout.resources, config.project.mod_id),
        b"{\n}\n".to_vec(),
    );
    Ok(files)
}
