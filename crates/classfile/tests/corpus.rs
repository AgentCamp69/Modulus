use std::path::{Path, PathBuf};

use modulus_classfile::{ClassFile, RawClass};

fn collect_classes(directory: &Path, into: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_classes(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "class") {
            into.push(path);
        }
    }
}

#[test]
#[ignore = "needs MODULUS_CLASS_CORPUS pointing at a directory of extracted class files"]
fn parses_every_class_in_corpus() {
    let root = PathBuf::from(std::env::var("MODULUS_CLASS_CORPUS").unwrap_or_default());
    let mut classes = Vec::new();
    collect_classes(&root, &mut classes);
    assert!(!classes.is_empty(), "no class files under {}", root.display());
    let failures: Vec<String> = classes
        .iter()
        .filter_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            if let Err(error) = ClassFile::parse(&bytes) {
                return Some(format!("{}: {error}", path.display()));
            }
            match RawClass::parse(&bytes).and_then(|raw| raw.to_bytes()) {
                Ok(written) if written == bytes => None,
                Ok(_) => Some(format!("{}: round trip changed bytes", path.display())),
                Err(error) => Some(format!("{}: raw round trip: {error}", path.display())),
            }
        })
        .collect();
    assert!(failures.is_empty(), "{} of {} failed:\n{}", failures.len(), classes.len(), failures.join("\n"));
    println!("parsed {} classes", classes.len());
}
