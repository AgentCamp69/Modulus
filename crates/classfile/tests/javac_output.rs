use std::path::PathBuf;

use modulus_classfile::{AccessFlags, ClassFile, ClassFileError, ClassVersion};

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

#[test]
fn reads_java_21_record() {
    let class = ClassFile::parse(&fixture("Shapes$Circle.class")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(class.version, ClassVersion::for_release(21));
    assert_eq!(class.version.java_release(), Some(21));
    assert_eq!(class.name, "demo/Shapes$Circle");
    assert_eq!(class.super_name.as_deref(), Some("java/lang/Record"));
    assert_eq!(class.interfaces, ["demo/Shapes"]);
    assert!(class.access.contains(AccessFlags::FINAL));
    assert!(class.attribute("Record").is_some());
    assert!(class.methods.iter().any(|m| m.name == "r" && m.descriptor == "()D"));
}

#[test]
fn reads_sealed_interface() {
    let class = ClassFile::parse(&fixture("Shapes.class")).unwrap_or_else(|e| panic!("{e}"));
    assert!(class.access.contains(AccessFlags::INTERFACE));
    assert!(class.attribute("PermittedSubclasses").is_some());
    let referenced: Vec<&str> = class.constant_pool.referenced_classes().collect();
    assert!(referenced.contains(&"demo/Shapes$Square"));
}

#[test]
fn rejects_truncated_class() {
    let bytes = fixture("Shapes.class");
    let error = ClassFile::parse(&bytes[..bytes.len() / 2]).err();
    assert!(matches!(error, Some(ClassFileError::UnexpectedEnd { .. })));
}

#[test]
fn rejects_non_class_data() {
    assert_eq!(ClassFile::parse(b"PK\x03\x04rest").err(), Some(ClassFileError::BadMagic(0x504b_0304)));
}
