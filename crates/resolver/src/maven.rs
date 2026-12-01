use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::pom::{Pom, PomDependency, interpolate, parse_pom};
use crate::{Coordinate, ResolveError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    pub name: String,
    pub url: String,
}

impl Repository {
    pub fn new(name: &str, url: &str) -> Result<Self, ResolveError> {
        if !url.starts_with("https://") {
            return Err(ResolveError::InsecureUrl(url.to_owned()));
        }
        Ok(Self { name: name.to_owned(), url: url.trim_end_matches('/').to_owned() })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PomRequest {
    pub coordinate: Coordinate,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedArtifact {
    pub coordinate: Coordinate,
    pub packaging: String,
    pub depth: usize,
    pub requested_by: String,
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionConflict {
    pub module: String,
    pub selected: String,
    pub rejected: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resolution {
    pub artifacts: Vec<ResolvedArtifact>,
    pub conflicts: Vec<VersionConflict>,
    pub missing_poms: Vec<Coordinate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    NeedPoms(Vec<PomRequest>),
    Resolved(Resolution),
}

#[derive(Debug, Clone)]
enum PomState {
    Present(Box<Pom>),
    Absent,
}

struct Pending {
    coordinate: Coordinate,
    depth: usize,
    requested_by: String,
    exclusions: Vec<(String, String)>,
}

struct Effective {
    packaging: String,
    dependencies: Vec<PomDependency>,
    managed: HashMap<String, String>,
    properties: HashMap<String, String>,
}

enum Lookup {
    Found(Effective),
    Absent,
    Needs(Vec<Coordinate>),
}

#[derive(Debug, Clone, Default)]
pub struct MavenResolver {
    repositories: Vec<Repository>,
    poms: HashMap<String, PomState>,
}

const COMPILE_SCOPES: [&str; 2] = ["compile", "provided"];

impl MavenResolver {
    pub fn new(repositories: Vec<Repository>) -> Self {
        Self { repositories, poms: HashMap::new() }
    }

    pub fn urls(&self, coordinate: &Coordinate) -> Vec<String> {
        self.repositories.iter().map(|repository| format!("{}/{}", repository.url, coordinate.path())).collect()
    }

    pub fn provide_pom(&mut self, coordinate: &Coordinate, bytes: Option<&[u8]>) -> Result<(), ResolveError> {
        let key = coordinate.pom().to_string();
        let state = match bytes {
            Some(bytes) => PomState::Present(Box::new(parse_pom(bytes, &key)?)),
            None => PomState::Absent,
        };
        self.poms.insert(key, state);
        Ok(())
    }

    pub fn resolve(&self, roots: &[Coordinate]) -> Result<Progress, ResolveError> {
        let mut needed: BTreeSet<Coordinate> = BTreeSet::new();
        let mut resolution = Resolution::default();
        let mut selected: HashMap<String, (String, usize)> = HashMap::new();
        let mut conflicts: HashMap<String, Vec<(String, String)>> = HashMap::new();
        let mut queue: VecDeque<Pending> = roots
            .iter()
            .map(|root| Pending { coordinate: root.clone(), depth: 0, requested_by: "project".to_owned(), exclusions: Vec::new() })
            .collect();

        while let Some(Pending { coordinate, depth, requested_by, exclusions }) = queue.pop_front() {
            let module = coordinate.module();
            if let Some((version, _)) = selected.get(&module) {
                if *version != coordinate.version {
                    conflicts.entry(module).or_default().push((coordinate.version.clone(), requested_by));
                }
                continue;
            }
            selected.insert(module.clone(), (coordinate.version.clone(), depth));
            let lookup = self.effective(&coordinate.pom(), 0)?;
            let packaging = match &lookup {
                Lookup::Found(effective) => effective.packaging.clone(),
                _ => "jar".to_owned(),
            };
            resolution.artifacts.push(ResolvedArtifact {
                urls: if packaging == "pom" { Vec::new() } else { self.urls(&coordinate) },
                coordinate: coordinate.clone(),
                packaging,
                depth,
                requested_by: requested_by.clone(),
            });
            let effective = match lookup {
                Lookup::Found(effective) => effective,
                Lookup::Absent => {
                    resolution.missing_poms.push(coordinate.pom());
                    continue;
                }
                Lookup::Needs(missing) => {
                    needed.extend(missing);
                    continue;
                }
            };
            for dependency in &effective.dependencies {
                let scope = dependency.scope.as_deref().unwrap_or("compile");
                let is_jar = dependency.kind.as_deref().is_none_or(|kind| kind == "jar");
                let excluded = exclusions.iter().any(|(group, artifact)| {
                    (group == "*" || *group == dependency.group) && (artifact == "*" || *artifact == dependency.artifact)
                });
                if !COMPILE_SCOPES.contains(&scope) || dependency.optional || !is_jar || excluded {
                    continue;
                }
                if depth > 0 && scope == "provided" {
                    continue;
                }
                let child = self.child_coordinate(dependency, &effective, &coordinate)?;
                let mut child_exclusions = exclusions.clone();
                child_exclusions.extend(dependency.exclusions.iter().cloned());
                queue.push_back(Pending { coordinate: child, depth: depth + 1, requested_by: coordinate.to_string(), exclusions: child_exclusions });
            }
        }

        if !needed.is_empty() {
            return Ok(Progress::NeedPoms(
                needed.into_iter().map(|coordinate| PomRequest { urls: self.urls(&coordinate), coordinate }).collect(),
            ));
        }
        let mut conflicts: Vec<VersionConflict> = conflicts
            .into_iter()
            .map(|(module, rejected)| VersionConflict {
                selected: selected.get(&module).map(|(version, _)| version.clone()).unwrap_or_default(),
                module,
                rejected,
            })
            .collect();
        conflicts.sort_by(|a, b| a.module.cmp(&b.module));
        resolution.conflicts = conflicts;
        Ok(Progress::Resolved(resolution))
    }

    fn child_coordinate(&self, dependency: &PomDependency, effective: &Effective, parent: &Coordinate) -> Result<Coordinate, ResolveError> {
        let group = interpolate(&dependency.group, &effective.properties);
        let artifact = interpolate(&dependency.artifact, &effective.properties);
        let version = dependency
            .version
            .as_deref()
            .map(|version| interpolate(version, &effective.properties))
            .or_else(|| effective.managed.get(&format!("{group}:{artifact}")).cloned())
            .ok_or_else(|| ResolveError::InvalidPom {
                coordinate: parent.to_string(),
                reason: format!("dependency {group}:{artifact} has no version"),
            })?;
        if version.starts_with('[') || version.starts_with('(') || version.contains("${") {
            return Err(ResolveError::InvalidPom {
                coordinate: parent.to_string(),
                reason: format!("dependency {group}:{artifact} uses unsupported version {version:?}"),
            });
        }
        let mut child = Coordinate::new(&group, &artifact, &version)?;
        child.classifier = dependency.classifier.clone();
        Ok(child)
    }

    fn effective(&self, pom_coordinate: &Coordinate, depth: usize) -> Result<Lookup, ResolveError> {
        if depth > 16 {
            return Err(ResolveError::InvalidPom { coordinate: pom_coordinate.to_string(), reason: "parent chain too deep".into() });
        }
        let pom = match self.poms.get(&pom_coordinate.to_string()) {
            None => return Ok(Lookup::Needs(vec![pom_coordinate.clone()])),
            Some(PomState::Absent) => return Ok(Lookup::Absent),
            Some(PomState::Present(pom)) => pom,
        };
        let mut effective = match &pom.parent {
            Some((group, artifact, version)) => {
                let parent = Coordinate::new(group, artifact, version)?.pom();
                match self.effective(&parent, depth + 1)? {
                    Lookup::Found(parent) => parent,
                    Lookup::Absent => {
                        return Err(ResolveError::InvalidPom { coordinate: pom_coordinate.to_string(), reason: format!("parent {parent} not found") });
                    }
                    Lookup::Needs(missing) => return Ok(Lookup::Needs(missing)),
                }
            }
            None => Effective { packaging: String::new(), dependencies: Vec::new(), managed: HashMap::new(), properties: HashMap::new() },
        };
        let group = pom.group.clone().or_else(|| pom.parent.as_ref().map(|parent| parent.0.clone())).unwrap_or_default();
        let version = pom.version.clone().or_else(|| pom.parent.as_ref().map(|parent| parent.2.clone())).unwrap_or_default();
        effective.properties.extend(pom.properties.clone());
        for (key, value) in [("project.groupId", &group), ("project.version", &version), ("project.artifactId", &pom.artifact), ("pom.version", &version)] {
            effective.properties.insert(key.to_owned(), value.clone());
        }
        let mut imports = Vec::new();
        for managed in &pom.managed {
            let key = format!("{}:{}", interpolate(&managed.group, &effective.properties), interpolate(&managed.artifact, &effective.properties));
            let Some(version) = managed.version.as_deref().map(|v| interpolate(v, &effective.properties)) else { continue };
            if managed.scope.as_deref() == Some("import") {
                imports.push(Coordinate::parse(&format!("{key}:{version}"))?.pom());
            } else {
                effective.managed.insert(key, version);
            }
        }
        let mut missing = Vec::new();
        for import in imports {
            match self.effective(&import, depth + 1)? {
                Lookup::Found(imported) => {
                    for (key, version) in imported.managed {
                        effective.managed.entry(key).or_insert(version);
                    }
                }
                Lookup::Absent => {}
                Lookup::Needs(needed) => missing.extend(needed),
            }
        }
        if !missing.is_empty() {
            return Ok(Lookup::Needs(missing));
        }
        effective.dependencies = pom.dependencies.clone();
        effective.packaging = pom.packaging.clone().unwrap_or_else(|| "jar".to_owned());
        Ok(Lookup::Found(effective))
    }
}
