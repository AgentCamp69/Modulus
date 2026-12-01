use std::collections::BTreeMap;

use crate::{CONFIG_FILE, ProjectConfig, ProjectError};

pub type ProjectFiles = BTreeMap<String, Vec<u8>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: String,
    pub project_path: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLayout {
    pub config: ProjectConfig,
    pub sources: Vec<SourceFile>,
    pub resources: Vec<ResourceFile>,
    pub ignored: Vec<String>,
}

pub fn analyze(files: &ProjectFiles) -> Result<ProjectLayout, ProjectError> {
    let config_bytes = files.get(CONFIG_FILE).ok_or(ProjectError::MissingConfig)?;
    let config_text = std::str::from_utf8(config_bytes).map_err(|_| ProjectError::InvalidConfig("not UTF-8".into()))?;
    let config = ProjectConfig::parse(config_text)?;
    let source_prefix = format!("{}/", config.layout.sources);
    let resource_prefix = format!("{}/", config.layout.resources);
    let mut sources = Vec::new();
    let mut resources = Vec::new();
    let mut ignored = Vec::new();
    for (path, bytes) in files {
        if path == CONFIG_FILE {
            continue;
        }
        if let Some(relative) = path.strip_prefix(&source_prefix)
            && relative.ends_with(".java")
        {
            let text = String::from_utf8(bytes.clone())
                .map_err(|_| ProjectError::InvalidConfig(format!("{path} is not UTF-8 text")))?;
            sources.push(SourceFile { path: relative.to_owned(), project_path: path.clone(), text });
        } else if let Some(relative) = path.strip_prefix(&resource_prefix) {
            resources.push(ResourceFile { path: relative.to_owned(), bytes: bytes.clone() });
        } else {
            ignored.push(path.clone());
        }
    }
    Ok(ProjectLayout { config, sources, resources, ignored })
}
