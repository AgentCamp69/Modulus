use modulus_fabric_metadata::is_valid_mod_id;
use serde::{Deserialize, Serialize};

use crate::ProjectError;

pub const CONFIG_FILE: &str = "modulus.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    pub project: ProjectSection,
    pub minecraft: MinecraftSection,
    pub fabric: FabricSection,
    #[serde(default)]
    pub layout: LayoutSection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSection {
    pub name: String,
    pub mod_id: String,
    pub version: String,
    pub package: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MinecraftSection {
    pub version: String,
    pub java: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yarn: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FabricSection {
    pub loader: String,
    pub api: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayoutSection {
    pub sources: String,
    pub resources: String,
}

impl Default for LayoutSection {
    fn default() -> Self {
        Self { sources: "src/main/java".into(), resources: "src/main/resources".into() }
    }
}

const JAVA_KEYWORDS: [&str; 51] = [
    "abstract", "assert", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue", "default", "do",
    "double", "else", "enum", "extends", "final", "finally", "float", "for", "goto", "if", "implements", "import",
    "instanceof", "int", "interface", "long", "native", "new", "package", "private", "protected", "public", "return",
    "short", "static", "strictfp", "super", "switch", "synchronized", "this", "throw", "throws", "transient", "try",
    "void", "volatile", "while", "_",
];

pub fn is_valid_package(package: &str) -> bool {
    !package.is_empty()
        && package.split('.').all(|segment| {
            let mut chars = segment.chars();
            chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
                && !JAVA_KEYWORDS.contains(&segment)
                && segment != "true"
                && segment != "false"
                && segment != "null"
        })
}

fn is_safe_relative_directory(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && path.split('/').all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn is_version_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
}

impl ProjectConfig {
    pub fn parse(text: &str) -> Result<Self, ProjectError> {
        let config: Self = toml::from_str(text).map_err(|error| ProjectError::InvalidConfig(error.message().to_owned()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn to_toml(&self) -> Result<String, ProjectError> {
        toml::to_string_pretty(self).map_err(|error| ProjectError::InvalidConfig(error.to_string()))
    }

    pub fn validate(&self) -> Result<(), ProjectError> {
        let fail = |field: &'static str, reason: &str| Err(ProjectError::InvalidField { field, reason: reason.to_owned() });
        if self.project.name.trim().is_empty() || self.project.name.len() > 100 {
            return fail("project.name", "must be 1 to 100 characters");
        }
        if !is_valid_mod_id(&self.project.mod_id) {
            return fail("project.mod_id", "must match ^[a-z][a-z0-9-_]{1,63}$");
        }
        if !is_version_text(&self.project.version) {
            return fail("project.version", "must be a version such as 1.0.0");
        }
        if !is_valid_package(&self.project.package) {
            return fail("project.package", "must be a valid Java package name such as com.example.mod");
        }
        for (field, value) in [
            ("minecraft.version", &self.minecraft.version),
            ("fabric.loader", &self.fabric.loader),
            ("fabric.api", &self.fabric.api),
        ] {
            if !is_version_text(value) {
                return fail(field, "is not a valid version");
            }
        }
        if !matches!(self.minecraft.java, 21 | 25) {
            return fail("minecraft.java", "MODULUS compiles for Java 21 and Java 25");
        }
        if self.minecraft.yarn.as_deref().is_some_and(|yarn| !is_version_text(yarn)) {
            return fail("minecraft.yarn", "is not a valid Yarn version");
        }
        if !is_safe_relative_directory(&self.layout.sources) || !is_safe_relative_directory(&self.layout.resources) {
            return fail("layout", "directories must be relative paths inside the project");
        }
        if self.layout.sources == self.layout.resources {
            return fail("layout", "sources and resources must be different directories");
        }
        Ok(())
    }
}
