use serde::Deserialize;
use serde_json::{Map, Value};

use crate::{CONFIG_FILE, ProjectConfig, ProjectError, ProjectFiles};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Target {
    pub minecraft: String,
    pub java: u16,
    pub loader: String,
    pub fabric_api: String,
    pub yarn: Option<String>,
}

pub fn retarget(files: &mut ProjectFiles, target: &Target) -> Result<ProjectConfig, ProjectError> {
    let text = files.get(CONFIG_FILE).ok_or(ProjectError::MissingConfig)?;
    let mut config = ProjectConfig::parse(&String::from_utf8_lossy(text))?;
    config.minecraft.version = target.minecraft.clone();
    config.minecraft.java = target.java;
    config.minecraft.yarn = target.yarn.clone();
    config.fabric.loader = target.loader.clone();
    config.fabric.api = target.fabric_api.clone();
    config.validate()?;
    files.insert(CONFIG_FILE.into(), config.to_toml()?.into_bytes());

    let metadata_path = format!("{}/fabric.mod.json", config.layout.resources);
    if let Some(bytes) = files.get(&metadata_path) {
        let mut root: Map<String, Value> = serde_json::from_slice(bytes)
            .map_err(|error| ProjectError::InvalidConfig(format!("{metadata_path}: {error}")))?;
        let depends = root.entry("depends").or_insert_with(|| Value::Object(Map::new()));
        if let Value::Object(depends) = depends {
            depends.insert("minecraft".into(), Value::String(format!("~{}", target.minecraft)));
            depends.insert("java".into(), Value::String(format!(">={}", target.java)));
            depends.insert("fabricloader".into(), Value::String(format!(">={}", target.loader)));
        }
        let mut text = serde_json::to_string_pretty(&root).map_err(|error| ProjectError::InvalidConfig(error.to_string()))?;
        text.push('\n');
        files.insert(metadata_path, text.into_bytes());
    }
    Ok(config)
}
