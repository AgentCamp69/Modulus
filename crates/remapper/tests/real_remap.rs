use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;

use modulus_archive::{ArchiveReader, ReadLimits};
use modulus_classfile::{ClassFile, Constant};
use modulus_mappings::{MappingTree, parse_proguard, parse_tiny_v2};
use modulus_remapper::{ClassOutput, MemberResolver, Remapping, hierarchy_of, remap_jar};

fn artifacts() -> PathBuf {
    PathBuf::from(std::env::var("MODULUS_MAPPING_ARTIFACTS").unwrap_or_default())
}

fn tree(version: &str) -> MappingTree {
    let jar = std::fs::read(artifacts().join(format!("intermediary-{version}-v2.jar"))).unwrap_or_default();
    let reader = ArchiveReader::new(&jar, ReadLimits::DEPENDENCY).unwrap_or_else(|e| panic!("{e}"));
    let tiny = reader.find("mappings/mappings.tiny").map(|e| reader.read(e)).and_then(Result::ok).unwrap_or_default();
    let mut tree = parse_tiny_v2(&String::from_utf8_lossy(&tiny)).unwrap_or_else(|e| panic!("{e}"));
    let mojang = std::fs::read_to_string(artifacts().join(version).join("client_mappings.txt")).unwrap_or_default();
    tree.merge(&parse_proguard(&mojang, "official", "named").unwrap_or_else(|e| panic!("{e}"))).unwrap_or_else(|e| panic!("{e}"));
    tree
}

#[derive(Debug, PartialEq, Eq)]
struct Shape {
    super_name: Option<String>,
    interfaces: Vec<String>,
    fields: BTreeSet<(String, String)>,
    methods: BTreeSet<(String, String)>,
    classes: BTreeSet<String>,
    references: BTreeSet<(u8, String, String, String)>,
}

fn shapes(jar: &[u8]) -> BTreeMap<String, Shape> {
    let reader = ArchiveReader::new(jar, ReadLimits::DEPENDENCY).unwrap_or_else(|e| panic!("{e}"));
    let mut shapes = BTreeMap::new();
    for entry in reader.files().filter(|e| e.path.as_str().ends_with(".class") && !e.path.as_str().starts_with("META-INF")) {
        let class = ClassFile::parse(&reader.read(entry).unwrap_or_default()).unwrap_or_else(|e| panic!("{}: {e}", entry.path));
        let pool = &class.constant_pool;
        let mut references = BTreeSet::new();
        let mut classes = BTreeSet::new();
        for (_, constant) in pool.entries() {
            let (kind, owner, name_and_type) = match constant {
                Constant::Class { name } => {
                    classes.insert(pool.utf8(*name).unwrap_or_default().to_owned());
                    continue;
                }
                Constant::FieldRef { class, name_and_type } => (0, *class, *name_and_type),
                Constant::MethodRef { class, name_and_type } => (1, *class, *name_and_type),
                Constant::InterfaceMethodRef { class, name_and_type } => (2, *class, *name_and_type),
                _ => continue,
            };
            let Ok(Constant::NameAndType { name, descriptor }) = pool.get(name_and_type) else { continue };
            references.insert((
                kind,
                pool.class_name(owner).unwrap_or_default().to_owned(),
                pool.utf8(*name).unwrap_or_default().to_owned(),
                pool.utf8(*descriptor).unwrap_or_default().to_owned(),
            ));
        }
        shapes.insert(class.name.clone(), Shape {
            super_name: class.super_name.clone(),
            interfaces: class.interfaces.clone(),
            fields: class.fields.iter().map(|f| (f.name.clone(), f.descriptor.clone())).collect(),
            methods: class.methods.iter().map(|m| (m.name.clone(), m.descriptor.clone())).collect(),
            classes,
            references,
        });
    }
    shapes
}

fn round_trip(version: &str) {
    let client = std::fs::read(artifacts().join(version).join("client.jar")).unwrap_or_else(|e| panic!("{e}"));
    let tree = tree(version);
    let started = Instant::now();
    let to_named = Remapping::between(&tree, "official", "named").unwrap_or_else(|e| panic!("{e}"));
    let official_hierarchy = hierarchy_of(&[&client]).unwrap_or_else(|e| panic!("{e}"));
    let mut resolver = MemberResolver::new(&to_named, &official_hierarchy);
    let named = remap_jar(&client, &mut resolver, None, ClassOutput::Full).unwrap_or_else(|e| panic!("{e}"));
    let forward = started.elapsed();

    let named_shapes = shapes(&named.bytes);
    let item = named_shapes.get("net/minecraft/world/item/Item").unwrap_or_else(|| panic!("no named Item"));
    assert!(item.methods.iter().any(|(name, descriptor)| name == "getDefaultInstance" && descriptor == "()Lnet/minecraft/world/item/ItemStack;"));
    let obfuscated_left = named_shapes.keys().filter(|name| !name.contains('/')).count();
    println!("{version}: {} classes remapped to named in {} ms; classes still in the default package: {obfuscated_left}", named.classes, forward.as_millis());

    let to_official = Remapping::between(&tree, "named", "official").unwrap_or_else(|e| panic!("{e}"));
    let named_hierarchy = hierarchy_of(&[&named.bytes]).unwrap_or_else(|e| panic!("{e}"));
    let mut back_resolver = MemberResolver::new(&to_official, &named_hierarchy);
    let restored = remap_jar(&named.bytes, &mut back_resolver, None, ClassOutput::Full).unwrap_or_else(|e| panic!("{e}"));

    let original = shapes(&client);
    let restored = shapes(&restored.bytes);
    assert_eq!(original.len(), restored.len());
    let mut mismatches = Vec::new();
    for (name, shape) in &original {
        match restored.get(name) {
            None => mismatches.push(format!("{name}: missing after round trip")),
            Some(other) if other != shape => {
                let detail = if other.references != shape.references {
                    let lost: Vec<_> = shape.references.difference(&other.references).take(2).collect();
                    let gained: Vec<_> = other.references.difference(&shape.references).take(2).collect();
                    format!("references lost {lost:?} gained {gained:?}")
                } else if other.methods != shape.methods {
                    format!("methods {:?}", shape.methods.symmetric_difference(&other.methods).take(3).collect::<Vec<_>>())
                } else {
                    "header, fields or class constants differ".into()
                };
                mismatches.push(format!("{name}: {detail}"));
            }
            Some(_) => {}
        }
    }
    println!("{version}: round trip mismatches: {}", mismatches.len());
    for mismatch in mismatches.iter().take(8) {
        println!("    {mismatch}");
    }
    assert!(mismatches.is_empty());
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS with client jars and mappings"]
fn round_trips_minecraft_1_21_1() {
    round_trip("1.21.1");
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS with client jars and mappings"]
fn round_trips_minecraft_1_21_11() {
    round_trip("1.21.11");
}
