use std::collections::BTreeMap;

use modulus_archive::{ArchivePath, ArchiveReader, ArchiveWriter, CompressionMethod, ReadLimits};
use modulus_classfile::{RawClass, RawMember};

use crate::{ClassHierarchy, MemberResolver, RemapError, StringValueHook, remap_class};

const ACC_PRIVATE: u16 = 0x0002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassOutput {
    Full,
    ApiStubs,
}

#[derive(Debug)]
pub struct RemappedJar {
    pub bytes: Vec<u8>,
    pub classes: usize,
    pub resources: usize,
}

impl ClassHierarchy {
    pub fn add_jar(&mut self, jar: &[u8]) -> Result<usize, RemapError> {
        let reader = ArchiveReader::new(jar, ReadLimits::DEPENDENCY)?;
        let mut added = 0;
        for entry in reader.files() {
            if is_class(entry.path.as_str()) && self.add_class(&reader.read(entry)?) {
                added += 1;
            }
        }
        Ok(added)
    }
}

fn is_class(path: &str) -> bool {
    path.ends_with(".class") && !path.ends_with("module-info.class") && !path.starts_with("META-INF/")
}

fn is_signature_file(path: &str) -> bool {
    let upper = path.to_ascii_uppercase();
    upper.starts_with("META-INF/") && [".SF", ".RSA", ".DSA", ".EC"].iter().any(|suffix| upper.ends_with(suffix))
}

pub fn remap_jar<'d>(
    jar: &[u8],
    resolver: &mut MemberResolver<'_>,
    mut hook: Option<&mut (dyn StringValueHook + 'd)>,
    output: ClassOutput,
) -> Result<RemappedJar, RemapError> {
    let reader = ArchiveReader::new(jar, ReadLimits::DEPENDENCY)?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut classes = 0;
    let mut resources = 0;
    for entry in reader.files() {
        let path = entry.path.as_str();
        if is_signature_file(path) || path.ends_with("module-info.class") || path.starts_with("META-INF/versions/") {
            continue;
        }
        let bytes = reader.read(entry)?;
        let (target, data) = if is_class(path) {
            let remapped = remap_class(&bytes, resolver, hook.as_deref_mut())?;
            let data = match output {
                ClassOutput::Full => remapped.bytes,
                ClassOutput::ApiStubs => strip_to_api(&remapped.bytes, &remapped.name)?,
            };
            classes += 1;
            (format!("{}.class", remapped.name), data)
        } else {
            if output == ClassOutput::ApiStubs {
                continue;
            }
            resources += 1;
            (path.to_owned(), bytes)
        };
        if files.insert(target.clone(), data).is_some() {
            return Err(RemapError::Malformed { class: target, reason: "two entries remap to the same path".into() });
        }
    }
    let mut writer = ArchiveWriter::new();
    for (path, data) in &files {
        writer.add_file(&ArchivePath::new(path.as_str())?, data, CompressionMethod::Deflated)?;
    }
    Ok(RemappedJar { bytes: writer.finish()?, classes, resources })
}

pub fn strip_to_api(bytes: &[u8], class_name: &str) -> Result<Vec<u8>, RemapError> {
    let error = |error| RemapError::ClassFile { class: class_name.to_owned(), error };
    let mut class = RawClass::parse(bytes).map_err(error)?;
    let keep = |member: &RawMember| member.access & ACC_PRIVATE == 0;
    class.fields.retain(keep);
    class.methods.retain(keep);
    let code = class.constant_pool.entries().find_map(|(index, constant)| match constant {
        modulus_classfile::Constant::Utf8(text) if text == "Code" => Some(index),
        _ => None,
    });
    if let Some(code) = code {
        for method in &mut class.methods {
            method.attributes.retain(|attribute| attribute.name != code);
        }
    }
    class.to_bytes().map_err(error)
}

pub fn hierarchy_of(jars: &[&[u8]]) -> Result<ClassHierarchy, RemapError> {
    let mut hierarchy = ClassHierarchy::new();
    for jar in jars {
        hierarchy.add_jar(jar)?;
    }
    Ok(hierarchy)
}
