use std::fmt;

use modulus_archive::{ArchiveReader, ReadLimits};
use modulus_classfile::{ClassFile, ClassVersion};
use modulus_fabric_metadata::{IssueSeverity, ModContents, ModMetadata, check_references, parse};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub location: String,
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = if self.severity == Severity::Error { "error" } else { "warning" };
        write!(f, "{}: {label}: {}", self.location, self.message)
    }
}

#[derive(Debug, Clone)]
pub struct Expectations<'a> {
    pub java_release: u16,
    pub mod_id: Option<&'a str>,
    pub required_classes: &'a [&'a str],
    pub forbidden_classes: Option<&'a std::collections::HashSet<String>>,
}

#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    pub findings: Vec<Finding>,
    pub metadata: Option<ModMetadata>,
    pub class_count: usize,
    pub resource_count: usize,
    pub uncompressed_size: u64,
}

impl ValidationReport {
    pub fn passed(&self) -> bool {
        self.findings.iter().all(|finding| finding.severity != Severity::Error)
    }

    fn error(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.findings.push(Finding { severity: Severity::Error, location: location.into(), message: message.into() });
    }

    fn warning(&mut self, location: impl Into<String>, message: impl Into<String>) {
        self.findings.push(Finding { severity: Severity::Warning, location: location.into(), message: message.into() });
    }
}

struct JarView<'a> {
    reader: &'a ArchiveReader<'a>,
}

impl ModContents for JarView<'_> {
    fn contains(&self, path: &str) -> bool {
        self.reader.find(path).is_some()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.reader.find(path).and_then(|entry| self.reader.read(entry).ok())
    }
}

pub fn validate_mod_jar(bytes: &[u8], expectations: &Expectations<'_>) -> ValidationReport {
    let mut report = ValidationReport::default();
    let reader = match ArchiveReader::new(bytes, ReadLimits::UNTRUSTED_PROJECT) {
        Ok(reader) => reader,
        Err(error) => {
            report.error("archive", error.to_string());
            return report;
        }
    };
    let view = JarView { reader: &reader };
    check_manifest(&view, &mut report);
    check_metadata(&view, expectations, &mut report);
    check_classes(&reader, expectations, &mut report);
    for required in expectations.required_classes {
        let path = format!("{}.class", required.replace('.', "/"));
        if reader.find(&path).is_none() {
            report.error(path, "expected class is missing");
        }
    }
    report
}

fn check_manifest(view: &JarView<'_>, report: &mut ValidationReport) {
    match view.read("META-INF/MANIFEST.MF") {
        Some(manifest) if manifest.starts_with(b"Manifest-Version: ") => {}
        Some(_) => report.error("META-INF/MANIFEST.MF", "does not start with Manifest-Version"),
        None => report.error("META-INF/MANIFEST.MF", "is missing"),
    }
}

fn check_metadata(view: &JarView<'_>, expectations: &Expectations<'_>, report: &mut ValidationReport) {
    let Some(json) = view.read("fabric.mod.json") else {
        report.error("fabric.mod.json", "is missing");
        return;
    };
    let Ok(text) = String::from_utf8(json) else {
        report.error("fabric.mod.json", "is not UTF-8");
        return;
    };
    let outcome = parse(&text);
    for issue in outcome.issues {
        let location = format!("fabric.mod.json: {}", issue.location);
        match issue.severity {
            IssueSeverity::Error => report.error(location, issue.message),
            IssueSeverity::Warning => report.warning(location, issue.message),
        }
    }
    let Some(metadata) = outcome.metadata else { return };
    if let Some(expected) = expectations.mod_id
        && metadata.id != expected
    {
        report.error("fabric.mod.json: id", format!("is {:?}, project declares {expected:?}", metadata.id));
    }
    for issue in check_references(&metadata, view) {
        report.error(format!("fabric.mod.json: {}", issue.location), issue.message);
    }
    check_entrypoint_types(view, &metadata, report);
    report.metadata = Some(metadata);
}

fn expected_interface(kind: &str) -> Option<&'static str> {
    match kind {
        "main" => Some("net/fabricmc/api/ModInitializer"),
        "client" => Some("net/fabricmc/api/ClientModInitializer"),
        "server" => Some("net/fabricmc/api/DedicatedServerModInitializer"),
        _ => None,
    }
}

enum Implements {
    Yes,
    No,
    Unknown(String),
}

fn implements(view: &JarView<'_>, class_name: &str, interface: &str) -> Implements {
    let mut pending = vec![class_name.to_owned()];
    let mut visited = std::collections::HashSet::new();
    let mut unresolved = None;
    while let Some(name) = pending.pop() {
        if name == interface {
            return Implements::Yes;
        }
        if !visited.insert(name.clone()) || name.starts_with("java/") {
            continue;
        }
        let Some(class) = view.read(&format!("{name}.class")).and_then(|bytes| ClassFile::parse(&bytes).ok()) else {
            if name != class_name {
                unresolved.get_or_insert(name);
            }
            continue;
        };
        pending.extend(class.interfaces);
        pending.extend(class.super_name);
    }
    unresolved.map_or(Implements::No, Implements::Unknown)
}

fn check_entrypoint_types(view: &JarView<'_>, metadata: &ModMetadata, report: &mut ValidationReport) {
    for entrypoint in &metadata.entrypoints {
        let Some(interface) = expected_interface(&entrypoint.kind) else { continue };
        if entrypoint.adapter.as_deref().is_some_and(|adapter| adapter != "default") || entrypoint.value.contains("::") {
            continue;
        }
        let class_name = entrypoint.value.replace('.', "/");
        if view.reader.find(&format!("{class_name}.class")).is_none() {
            continue;
        }
        let location = format!("fabric.mod.json: entrypoints.{}", entrypoint.kind);
        match implements(view, &class_name, interface) {
            Implements::Yes => {}
            Implements::No => report.error(location, format!("{} does not implement {interface}", entrypoint.value)),
            Implements::Unknown(outside) => report.warning(
                location,
                format!("cannot confirm {} implements {interface}: supertype {outside} is outside the mod", entrypoint.value),
            ),
        }
    }
}

fn check_classes(reader: &ArchiveReader<'_>, expectations: &Expectations<'_>, report: &mut ValidationReport) {
    let expected = ClassVersion::for_release(expectations.java_release);
    for entry in reader.files() {
        report.uncompressed_size += entry.size;
        let path = entry.path.as_str();
        let Some(stem) = path.strip_suffix(".class") else {
            report.resource_count += 1;
            continue;
        };
        report.class_count += 1;
        if path.starts_with("META-INF/versions/") || stem.ends_with("module-info") || stem.ends_with("package-info") {
            continue;
        }
        let class = match reader.read(entry).map_err(|e| e.to_string()).and_then(|b| ClassFile::parse(&b).map_err(|e| e.to_string())) {
            Ok(class) => class,
            Err(reason) => {
                report.error(path, reason);
                continue;
            }
        };
        if class.name != stem {
            report.error(path, format!("declares class {}", class.name));
        }
        if let Some(forbidden) = expectations.forbidden_classes {
            let mut leaked: Vec<&str> = referenced_classes(&class).into_iter().filter(|name| forbidden.contains(*name)).collect();
            leaked.sort_unstable();
            leaked.dedup();
            if !leaked.is_empty() {
                report.error(path, format!("references development-only names that do not exist at runtime: {}", leaked.join(", ")));
            }
        }
        if class.version.uses_preview_features() {
            report.error(path, "depends on Java preview features");
        }
        if class.version.major > expected.major {
            report.error(path, format!("class version {} is newer than Java {}", class.version.major, expectations.java_release));
        } else if class.version.major < expected.major {
            report.warning(path, format!("class version {} is older than the Java {} target", class.version.major, expectations.java_release));
        }
    }
}

fn referenced_classes(class: &ClassFile) -> Vec<&str> {
    use modulus_classfile::Constant;
    let pool = &class.constant_pool;
    let mut descriptors: Vec<&str> = class.fields.iter().chain(&class.methods).map(|member| member.descriptor.as_str()).collect();
    let mut names = Vec::new();
    for (_, constant) in pool.entries() {
        match constant {
            Constant::Class { name } => {
                if let Ok(name) = pool.utf8(*name) {
                    if name.starts_with('[') {
                        descriptors.push(name);
                    } else {
                        names.push(name);
                    }
                }
            }
            Constant::FieldRef { name_and_type, .. }
            | Constant::MethodRef { name_and_type, .. }
            | Constant::InterfaceMethodRef { name_and_type, .. }
            | Constant::InvokeDynamic { name_and_type, .. }
            | Constant::Dynamic { name_and_type, .. } => {
                if let Ok(Constant::NameAndType { descriptor, .. }) = pool.get(*name_and_type)
                    && let Ok(descriptor) = pool.utf8(*descriptor)
                {
                    descriptors.push(descriptor);
                }
            }
            Constant::MethodType { descriptor } => {
                if let Ok(descriptor) = pool.utf8(*descriptor) {
                    descriptors.push(descriptor);
                }
            }
            _ => {}
        }
    }
    for descriptor in descriptors {
        let mut rest = descriptor;
        while let Some(start) = rest.find('L') {
            let after = &rest[start + 1..];
            let Some(end) = after.find(';') else { break };
            names.push(&after[..end]);
            rest = &after[end + 1..];
        }
    }
    names
}
