use serde_json::{Map, Value, json};

use crate::version_range::predicate_problem;
use crate::{IssueSeverity, MetadataIssue};

pub const SCHEMA_VERSION: u64 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Any,
    Client,
    Server,
}

impl Environment {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "*" => Some(Self::Any),
            "client" => Some(Self::Client),
            "server" => Some(Self::Server),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "*",
            Self::Client => "client",
            Self::Server => "server",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrypoint {
    pub kind: String,
    pub value: String,
    pub adapter: Option<String>,
}

impl Entrypoint {
    pub fn class_name(&self) -> &str {
        self.value.split_once("::").map_or(self.value.as_str(), |(class, _)| class)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixinConfigReference {
    pub config: String,
    pub environment: Option<Environment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DependencyKind {
    Depends,
    Recommends,
    Suggests,
    Conflicts,
    Breaks,
}

impl DependencyKind {
    pub const ALL: [DependencyKind; 5] = [Self::Depends, Self::Recommends, Self::Suggests, Self::Conflicts, Self::Breaks];

    pub fn key(self) -> &'static str {
        match self {
            Self::Depends => "depends",
            Self::Recommends => "recommends",
            Self::Suggests => "suggests",
            Self::Conflicts => "conflicts",
            Self::Breaks => "breaks",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub kind: DependencyKind,
    pub mod_id: String,
    pub any_of: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModMetadata {
    pub id: String,
    pub version: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub authors: Vec<String>,
    pub license: Option<String>,
    pub environment: Environment,
    pub entrypoints: Vec<Entrypoint>,
    pub mixins: Vec<MixinConfigReference>,
    pub access_widener: Option<String>,
    pub icons: Vec<String>,
    pub nested_jars: Vec<String>,
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone)]
pub struct ParseOutcome {
    pub metadata: Option<ModMetadata>,
    pub issues: Vec<MetadataIssue>,
}

pub fn is_valid_mod_id(id: &str) -> bool {
    let mut chars = id.chars();
    let starts_well = chars.next().is_some_and(|c| c.is_ascii_lowercase());
    starts_well
        && (2..=64).contains(&id.len())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

pub fn parse(json: &str) -> ParseOutcome {
    let mut parser = Parser { issues: Vec::new() };
    let metadata = match serde_json::from_str::<Value>(json) {
        Ok(Value::Object(root)) => parser.root(&root),
        Ok(_) => {
            parser.error("$", "fabric.mod.json must be a JSON object");
            None
        }
        Err(error) => {
            parser.error(format!("line {}, column {}", error.line(), error.column()), format!("invalid JSON: {error}"));
            None
        }
    };
    let has_errors = parser.issues.iter().any(|issue| issue.severity == IssueSeverity::Error);
    ParseOutcome { metadata: if has_errors { None } else { metadata }, issues: parser.issues }
}

struct Parser {
    issues: Vec<MetadataIssue>,
}

impl Parser {
    fn error(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.issues.push(MetadataIssue::error(location, message));
    }

    fn warning(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.issues.push(MetadataIssue::warning(location, message));
    }

    fn root(&mut self, root: &Map<String, Value>) -> Option<ModMetadata> {
        match root.get("schemaVersion") {
            Some(Value::Number(number)) if number.as_u64() == Some(SCHEMA_VERSION) => {}
            Some(other) => self.error("schemaVersion", format!("unsupported schema version {other}, expected 1")),
            None => self.error("schemaVersion", "missing; schema version 0 (Fabric Loader before 0.4.0) is not supported"),
        }
        let id = self.required_string(root, "id");
        if let Some(id) = &id
            && !is_valid_mod_id(id)
        {
            self.error("id", format!("{id:?} must match ^[a-z][a-z0-9-_]{{1,63}}$"));
        }
        let version = self.required_string(root, "version");
        if let Some(version) = &version
            && !looks_like_semver(version)
        {
            self.warning("version", format!("{version:?} is not Semantic Versioning; Fabric recommends SemVer"));
        }
        let metadata = ModMetadata {
            id: id.unwrap_or_default(),
            version: version.unwrap_or_default(),
            name: self.optional_string(root, "name"),
            description: self.optional_string(root, "description"),
            authors: self.people(root.get("authors"), "authors"),
            license: self.license(root.get("license")),
            environment: self.environment(root.get("environment")),
            entrypoints: self.entrypoints(root.get("entrypoints")),
            mixins: self.mixins(root.get("mixins")),
            access_widener: self.optional_string(root, "accessWidener"),
            icons: self.icons(root.get("icon")),
            nested_jars: self.nested_jars(root.get("jars")),
            dependencies: DependencyKind::ALL.into_iter().flat_map(|kind| self.dependencies(root, kind)).collect(),
        };
        if let Some(Value::Array(provides)) = root.get("provides") {
            for (index, provided) in provides.iter().enumerate() {
                if !provided.as_str().is_some_and(is_valid_mod_id) {
                    self.error(format!("provides[{index}]"), "must be a valid mod id");
                }
            }
        }
        Some(metadata)
    }

    fn required_string(&mut self, root: &Map<String, Value>, key: &str) -> Option<String> {
        match root.get(key) {
            Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
            Some(_) => {
                self.error(key, "must be a non-empty string");
                None
            }
            None => {
                self.error(key, "is required");
                None
            }
        }
    }

    fn optional_string(&mut self, root: &Map<String, Value>, key: &str) -> Option<String> {
        match root.get(key)? {
            Value::String(value) => Some(value.clone()),
            _ => {
                self.error(key, "must be a string");
                None
            }
        }
    }

    fn people(&mut self, value: Option<&Value>, key: &str) -> Vec<String> {
        let Some(value) = value else { return Vec::new() };
        let Value::Array(people) = value else {
            self.error(key, "must be an array");
            return Vec::new();
        };
        let mut names = Vec::new();
        for (index, person) in people.iter().enumerate() {
            match person {
                Value::String(name) => names.push(name.clone()),
                Value::Object(object) => match object.get("name") {
                    Some(Value::String(name)) => names.push(name.clone()),
                    _ => self.error(format!("{key}[{index}].name"), "is required"),
                },
                _ => self.error(format!("{key}[{index}]"), "must be a string or an object with a name"),
            }
        }
        names
    }

    fn license(&mut self, value: Option<&Value>) -> Option<String> {
        match value? {
            Value::String(license) => Some(license.clone()),
            Value::Array(licenses) if licenses.iter().all(Value::is_string) => {
                Some(licenses.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" AND "))
            }
            _ => {
                self.error("license", "must be a string or an array of strings");
                None
            }
        }
    }

    fn environment(&mut self, value: Option<&Value>) -> Environment {
        let Some(value) = value else { return Environment::Any };
        let parsed = match value {
            Value::String(text) => Environment::parse(text),
            Value::Array(values) => {
                let parsed: Option<Vec<Environment>> =
                    values.iter().map(|v| v.as_str().and_then(Environment::parse)).collect();
                match parsed.as_deref() {
                    Some([single]) => Some(*single),
                    Some(many) if !many.is_empty() => Some(Environment::Any),
                    _ => None,
                }
            }
            _ => None,
        };
        parsed.unwrap_or_else(|| {
            self.error("environment", "must be \"*\", \"client\" or \"server\"");
            Environment::Any
        })
    }

    fn entrypoints(&mut self, value: Option<&Value>) -> Vec<Entrypoint> {
        let Some(value) = value else { return Vec::new() };
        let Value::Object(kinds) = value else {
            self.error("entrypoints", "must be an object");
            return Vec::new();
        };
        let mut entrypoints = Vec::new();
        for (kind, list) in kinds {
            let Value::Array(list) = list else {
                self.error(format!("entrypoints.{kind}"), "must be an array");
                continue;
            };
            for (index, entry) in list.iter().enumerate() {
                let location = format!("entrypoints.{kind}[{index}]");
                let (value, adapter) = match entry {
                    Value::String(value) => (value.clone(), None),
                    Value::Object(object) => match (object.get("value"), object.get("adapter")) {
                        (Some(Value::String(value)), None) => (value.clone(), None),
                        (Some(Value::String(value)), Some(Value::String(adapter))) => (value.clone(), Some(adapter.clone())),
                        _ => {
                            self.error(location, "object entrypoints need a string value and an optional string adapter");
                            continue;
                        }
                    },
                    _ => {
                        self.error(location, "must be a string or an object");
                        continue;
                    }
                };
                if !is_java_reference(&value) {
                    self.error(location, format!("{value:?} is not a class name or Class::member reference"));
                    continue;
                }
                entrypoints.push(Entrypoint { kind: kind.clone(), value, adapter });
            }
        }
        entrypoints
    }

    fn mixins(&mut self, value: Option<&Value>) -> Vec<MixinConfigReference> {
        let Some(value) = value else { return Vec::new() };
        let Value::Array(list) = value else {
            self.error("mixins", "must be an array");
            return Vec::new();
        };
        let mut mixins = Vec::new();
        for (index, entry) in list.iter().enumerate() {
            let location = format!("mixins[{index}]");
            match entry {
                Value::String(config) => mixins.push(MixinConfigReference { config: config.clone(), environment: None }),
                Value::Object(object) => {
                    let Some(Value::String(config)) = object.get("config") else {
                        self.error(location, "object entries need a string config");
                        continue;
                    };
                    let environment = match object.get("environment") {
                        None => None,
                        Some(value) => match value.as_str().and_then(Environment::parse) {
                            Some(environment) => Some(environment),
                            None => {
                                self.error(format!("{location}.environment"), "must be \"*\", \"client\" or \"server\"");
                                None
                            }
                        },
                    };
                    mixins.push(MixinConfigReference { config: config.clone(), environment });
                }
                _ => self.error(location, "must be a string or an object"),
            }
        }
        mixins
    }

    fn icons(&mut self, value: Option<&Value>) -> Vec<String> {
        match value {
            None => Vec::new(),
            Some(Value::String(icon)) => vec![icon.clone()],
            Some(Value::Object(sizes)) => {
                let mut icons = Vec::new();
                for (size, path) in sizes {
                    match (size.parse::<u32>(), path) {
                        (Ok(_), Value::String(path)) => icons.push(path.clone()),
                        _ => self.error(format!("icon.{size}"), "keys must be widths and values must be paths"),
                    }
                }
                icons
            }
            Some(_) => {
                self.error("icon", "must be a path or an object of width to path");
                Vec::new()
            }
        }
    }

    fn nested_jars(&mut self, value: Option<&Value>) -> Vec<String> {
        let Some(value) = value else { return Vec::new() };
        let Value::Array(list) = value else {
            self.error("jars", "must be an array");
            return Vec::new();
        };
        let mut jars = Vec::new();
        for (index, entry) in list.iter().enumerate() {
            match entry.get("file") {
                Some(Value::String(file)) => jars.push(file.clone()),
                _ => self.error(format!("jars[{index}].file"), "is required"),
            }
        }
        jars
    }

    fn dependencies(&mut self, root: &Map<String, Value>, kind: DependencyKind) -> Vec<Dependency> {
        let key = kind.key();
        let Some(value) = root.get(key) else { return Vec::new() };
        let Value::Object(entries) = value else {
            self.error(key, "must be an object of mod id to version range");
            return Vec::new();
        };
        let mut dependencies = Vec::new();
        for (mod_id, range) in entries {
            let location = format!("{key}.{mod_id}");
            let any_of: Vec<String> = match range {
                Value::String(predicate) => vec![predicate.clone()],
                Value::Array(predicates) if predicates.iter().all(Value::is_string) => {
                    predicates.iter().filter_map(Value::as_str).map(str::to_owned).collect()
                }
                _ => {
                    self.error(location, "must be a version predicate string or an array of them");
                    continue;
                }
            };
            for predicate in &any_of {
                if let Some(problem) = predicate_problem(predicate) {
                    self.error(location.clone(), problem);
                }
            }
            dependencies.push(Dependency { kind, mod_id: mod_id.clone(), any_of });
        }
        dependencies
    }
}

fn looks_like_semver(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = core.split('.').collect();
    !parts.is_empty() && parts.len() <= 3 && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn is_java_reference(value: &str) -> bool {
    let (class, member) = match value.split_once("::") {
        Some((class, member)) => (class, Some(member)),
        None => (value, None),
    };
    let identifier = |part: &str| {
        let mut chars = part.chars();
        chars.next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    };
    class.split('.').all(identifier) && member.is_none_or(identifier)
}

impl ModMetadata {
    pub fn new(id: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            version: version.into(),
            name: None,
            description: None,
            authors: Vec::new(),
            license: None,
            environment: Environment::Any,
            entrypoints: Vec::new(),
            mixins: Vec::new(),
            access_widener: None,
            icons: Vec::new(),
            nested_jars: Vec::new(),
            dependencies: Vec::new(),
        }
    }

    pub fn to_json(&self) -> String {
        let mut root = Map::new();
        root.insert("schemaVersion".into(), json!(SCHEMA_VERSION));
        root.insert("id".into(), json!(self.id));
        root.insert("version".into(), json!(self.version));
        if let Some(name) = &self.name {
            root.insert("name".into(), json!(name));
        }
        if let Some(description) = &self.description {
            root.insert("description".into(), json!(description));
        }
        if !self.authors.is_empty() {
            root.insert("authors".into(), json!(self.authors));
        }
        if let Some(license) = &self.license {
            root.insert("license".into(), json!(license));
        }
        if let [icon] = self.icons.as_slice() {
            root.insert("icon".into(), json!(icon));
        }
        root.insert("environment".into(), json!(self.environment.as_str()));
        if !self.entrypoints.is_empty() {
            let mut kinds: Map<String, Value> = Map::new();
            for entrypoint in &self.entrypoints {
                let entry = match &entrypoint.adapter {
                    Some(adapter) => json!({ "adapter": adapter, "value": entrypoint.value }),
                    None => json!(entrypoint.value),
                };
                if let Value::Array(list) = kinds.entry(entrypoint.kind.clone()).or_insert_with(|| json!([])) {
                    list.push(entry);
                }
            }
            root.insert("entrypoints".into(), Value::Object(kinds));
        }
        if !self.mixins.is_empty() {
            let mixins: Vec<Value> = self
                .mixins
                .iter()
                .map(|mixin| match mixin.environment {
                    Some(environment) => json!({ "config": mixin.config, "environment": environment.as_str() }),
                    None => json!(mixin.config),
                })
                .collect();
            root.insert("mixins".into(), Value::Array(mixins));
        }
        if let Some(access_widener) = &self.access_widener {
            root.insert("accessWidener".into(), json!(access_widener));
        }
        for kind in DependencyKind::ALL {
            let entries: Map<String, Value> = self
                .dependencies
                .iter()
                .filter(|dependency| dependency.kind == kind)
                .map(|dependency| {
                    let range = match dependency.any_of.as_slice() {
                        [single] => json!(single),
                        many => json!(many),
                    };
                    (dependency.mod_id.clone(), range)
                })
                .collect();
            if !entries.is_empty() {
                root.insert(kind.key().into(), Value::Object(entries));
            }
        }
        let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
        text.push('\n');
        text
    }
}
