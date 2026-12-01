use serde_json::Value;

use crate::{Entrypoint, MetadataIssue, ModMetadata};

pub trait ModContents {
    fn contains(&self, path: &str) -> bool;

    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

const DEFAULT_ADAPTER: &str = "default";
const MIXIN_CLASS_LISTS: [&str; 3] = ["mixins", "client", "server"];

pub fn check_references(metadata: &ModMetadata, contents: &dyn ModContents) -> Vec<MetadataIssue> {
    let mut issues = Vec::new();
    for entrypoint in &metadata.entrypoints {
        check_entrypoint(entrypoint, contents, &mut issues);
    }
    for (index, mixin) in metadata.mixins.iter().enumerate() {
        let location = format!("mixins[{index}]");
        match contents.read(&mixin.config) {
            Some(bytes) => check_mixin_config(&mixin.config, &bytes, contents, &mut issues),
            None => issues.push(MetadataIssue::error(location, format!("{} is not in the mod", mixin.config))),
        }
    }
    let mut require = |location: String, path: &str| {
        if !contents.contains(path) {
            issues.push(MetadataIssue::error(location, format!("{path} is not in the mod")));
        }
    };
    if let Some(access_widener) = &metadata.access_widener {
        require("accessWidener".into(), access_widener);
    }
    for icon in &metadata.icons {
        require("icon".into(), icon);
    }
    for (index, jar) in metadata.nested_jars.iter().enumerate() {
        require(format!("jars[{index}].file"), jar);
    }
    issues
}

fn check_entrypoint(entrypoint: &Entrypoint, contents: &dyn ModContents, issues: &mut Vec<MetadataIssue>) {
    if entrypoint.adapter.as_deref().is_some_and(|adapter| adapter != DEFAULT_ADAPTER) {
        return;
    }
    let path = format!("{}.class", entrypoint.class_name().replace('.', "/"));
    if !contents.contains(&path) {
        issues.push(MetadataIssue::error(
            format!("entrypoints.{}", entrypoint.kind),
            format!("{} does not exist in the mod ({path} missing)", entrypoint.class_name()),
        ));
    }
}

fn check_mixin_config(config: &str, bytes: &[u8], contents: &dyn ModContents, issues: &mut Vec<MetadataIssue>) {
    let root = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(root)) => root,
        Ok(_) => return issues.push(MetadataIssue::error(config, "mixin config must be a JSON object")),
        Err(error) => return issues.push(MetadataIssue::error(config, format!("invalid JSON: {error}"))),
    };
    let package = match root.get("package") {
        Some(Value::String(package)) if !package.is_empty() => package.replace('.', "/"),
        _ => return issues.push(MetadataIssue::error(format!("{config}: package"), "is required")),
    };
    for list in MIXIN_CLASS_LISTS {
        let Some(value) = root.get(list) else { continue };
        let Value::Array(classes) = value else {
            issues.push(MetadataIssue::error(format!("{config}: {list}"), "must be an array of class names"));
            continue;
        };
        for (index, class) in classes.iter().enumerate() {
            let location = format!("{config}: {list}[{index}]");
            match class.as_str() {
                Some(name) => {
                    let path = format!("{package}/{}.class", name.replace('.', "/"));
                    if !contents.contains(&path) {
                        issues.push(MetadataIssue::error(location, format!("mixin class {path} is not in the mod")));
                    }
                }
                None => issues.push(MetadataIssue::error(location, "must be a string")),
            }
        }
    }
    if let Some(refmap) = root.get("refmap").and_then(Value::as_str)
        && !contents.contains(refmap)
    {
        issues.push(MetadataIssue::error(format!("{config}: refmap"), format!("{refmap} is not in the mod")));
    }
}
