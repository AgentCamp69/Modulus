use std::path::PathBuf;
use std::time::Instant;

use modulus_archive::{ArchiveReader, ReadLimits};
use modulus_mappings::{MappingTree, parse_proguard, parse_tiny_v2};

fn artifacts() -> PathBuf {
    PathBuf::from(std::env::var("MODULUS_MAPPING_ARTIFACTS").unwrap_or_default())
}

fn tiny_from_jar(name: &str) -> MappingTree {
    let bytes = std::fs::read(artifacts().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
    let reader = ArchiveReader::new(&bytes, ReadLimits::DEPENDENCY).unwrap_or_else(|error| panic!("{error}"));
    let entry = reader.find("mappings/mappings.tiny").unwrap_or_else(|| panic!("{name} has no mappings.tiny"));
    let text = String::from_utf8(reader.read(entry).unwrap_or_default()).unwrap_or_default();
    parse_tiny_v2(&text).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn mojang(version: &str) -> MappingTree {
    let text = std::fs::read_to_string(artifacts().join(version).join("client_mappings.txt")).unwrap_or_default();
    parse_proguard(&text, "official", "named").unwrap_or_else(|error| panic!("{error}"))
}

fn intermediary_class<'a>(tree: &'a MappingTree, intermediary: &str) -> &'a modulus_mappings::ClassEntry {
    let namespace = tree.namespace("intermediary").unwrap_or_default();
    tree.classes().iter().find(|class| class.name(namespace) == Some(intermediary)).unwrap_or_else(|| panic!("no {intermediary}"))
}

fn check_version(version: &str, yarn: &str) {
    let started = Instant::now();
    let mut with_mojang = tiny_from_jar(&format!("intermediary-{version}-v2.jar"));
    let intermediary_classes = with_mojang.classes().len();
    let mojang_tree = mojang(version);
    let mojang_report = with_mojang.merge(&mojang_tree).unwrap_or_else(|error| panic!("{error}"));
    let mut with_yarn = tiny_from_jar(&format!("intermediary-{version}-v2.jar"));
    let yarn_report = with_yarn.merge(&tiny_from_jar(yarn)).unwrap_or_else(|error| panic!("{error}"));
    println!(
        "{version}: {intermediary_classes} intermediary classes, mojang {:?}, yarn {:?}, {} ms",
        (mojang_report.matched_classes, mojang_report.added_classes, mojang_report.unmatched_members, mojang_report.conflicts.len()),
        (yarn_report.matched_classes, yarn_report.added_classes, yarn_report.unmatched_members, yarn_report.conflicts.len()),
        started.elapsed().as_millis()
    );
    assert_eq!(with_mojang.namespaces(), ["official", "intermediary", "named"]);
    assert!(mojang_report.conflicts.is_empty(), "{:?}", &mojang_report.conflicts[..5.min(mojang_report.conflicts.len())]);
    assert!(yarn_report.conflicts.is_empty(), "{:?}", &yarn_report.conflicts[..5.min(yarn_report.conflicts.len())]);
    assert!(with_mojang.duplicate_names().is_empty(), "{:?}", &with_mojang.duplicate_names()[..3]);
    assert!(with_yarn.duplicate_names().is_empty(), "{:?}", &with_yarn.duplicate_names()[..3]);

    let mojang_item = intermediary_class(&with_mojang, "net/minecraft/class_1792");
    let yarn_item = intermediary_class(&with_yarn, "net/minecraft/class_1792");
    assert_eq!(mojang_item.name(2), Some("net/minecraft/world/item/Item"));
    assert_eq!(yarn_item.name(2), Some("net/minecraft/item/Item"));
    assert_eq!(mojang_item.name(0), yarn_item.name(0));
    let default_instance = mojang_item
        .methods
        .iter()
        .find(|method| method.name(2) == Some("getDefaultInstance"))
        .unwrap_or_else(|| panic!("Item.getDefaultInstance missing"));
    let yarn_counterpart = yarn_item
        .methods
        .iter()
        .find(|method| method.name(1) == default_instance.name(1))
        .unwrap_or_else(|| panic!("no yarn counterpart"));
    println!("  Item.getDefaultInstance = {:?} = yarn {:?}", default_instance.name(1), yarn_counterpart.name(2));
    assert_eq!(yarn_counterpart.name(2), Some("getDefaultStack"));

    let named = with_mojang.namespace("named").unwrap_or_default();
    let unnamed = with_mojang.classes().iter().filter(|class| class.name(named).is_none()).count();
    println!("  intermediary classes without a Mojang name: {unnamed}");
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS with Mojang, intermediary and Yarn files"]
fn merges_real_1_21_1_mappings() {
    check_version("1.21.1", "yarn-1.21.1+build.3-v2.jar");
}

#[test]
#[ignore = "needs MODULUS_MAPPING_ARTIFACTS with Mojang, intermediary and Yarn files"]
fn merges_real_1_21_11_mappings() {
    check_version("1.21.11", "yarn-1.21.11+build.6-v2.jar");
}
