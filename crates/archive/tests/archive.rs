use std::process::Command;

use modulus_archive::{ArchiveError, ArchivePath, ArchiveReader, ArchiveWriter, CompressionMethod, ReadLimits};

fn path(value: &str) -> ArchivePath {
    ArchivePath::new(value).unwrap_or_else(|error| panic!("{error}"))
}

fn sample_archive() -> Vec<u8> {
    let mut writer = ArchiveWriter::new();
    let class_bytes = include_bytes!("../../classfile/tests/fixtures/Shapes.class");
    let manifest = b"Manifest-Version: 1.0\r\n\r\n";
    let steps: [Result<(), ArchiveError>; 5] = [
        writer.add_directory(&path("META-INF/")),
        writer.add_file(&path("META-INF/MANIFEST.MF"), manifest, CompressionMethod::Deflated),
        writer.add_file(&path("demo/Shapes.class"), class_bytes, CompressionMethod::Deflated),
        writer.add_file(&path("assets/demo/lang/en_us.json"), "{\"item\": \"Würfel\"}".as_bytes(), CompressionMethod::Stored),
        writer.add_file(&path("assets/demo/ünïcode.txt"), b"", CompressionMethod::Deflated),
    ];
    for step in steps {
        step.unwrap_or_else(|error| panic!("{error}"));
    }
    writer.finish().unwrap_or_else(|error| panic!("{error}"))
}

fn read(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, ArchiveError> {
    let reader = ArchiveReader::new(bytes, ReadLimits::UNTRUSTED_PROJECT)?;
    reader.files().map(|entry| Ok((entry.path.to_string(), reader.read(entry)?))).collect()
}

fn replace_all(bytes: &mut [u8], from: &[u8], to: &[u8]) {
    assert_eq!(from.len(), to.len());
    let mut index = 0;
    let mut replaced = 0;
    while index + from.len() <= bytes.len() {
        if &bytes[index..index + from.len()] == from {
            bytes[index..index + from.len()].copy_from_slice(to);
            replaced += 1;
        }
        index += 1;
    }
    assert!(replaced > 0);
}

#[test]
fn round_trips_files_and_names() {
    let files = read(&sample_archive()).unwrap_or_else(|error| panic!("{error}"));
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["META-INF/MANIFEST.MF", "demo/Shapes.class", "assets/demo/lang/en_us.json", "assets/demo/ünïcode.txt"]);
    assert_eq!(files[1].1, include_bytes!("../../classfile/tests/fixtures/Shapes.class"));
    assert_eq!(files[2].1, "{\"item\": \"Würfel\"}".as_bytes());
}

#[test]
fn output_is_deterministic() {
    assert_eq!(sample_archive(), sample_archive());
}

#[test]
fn writer_rejects_duplicates() {
    let mut writer = ArchiveWriter::new();
    assert!(writer.add_file(&path("a.txt"), b"1", CompressionMethod::Stored).is_ok());
    assert_eq!(
        writer.add_file(&path("a.txt"), b"2", CompressionMethod::Stored),
        Err(ArchiveError::DuplicateEntry("a.txt".into()))
    );
}

#[test]
fn reader_rejects_path_traversal() {
    let mut writer = ArchiveWriter::new();
    assert!(writer.add_file(&path("aa/evil"), b"x", CompressionMethod::Stored).is_ok());
    let mut bytes = writer.finish().unwrap_or_default();
    replace_all(&mut bytes, b"aa/evil", b"../evil");
    assert!(matches!(read(&bytes), Err(ArchiveError::UnsafePath { .. })));
}

#[test]
fn reader_rejects_duplicate_entries() {
    let mut writer = ArchiveWriter::new();
    assert!(writer.add_file(&path("x1"), b"a", CompressionMethod::Stored).is_ok());
    assert!(writer.add_file(&path("x2"), b"b", CompressionMethod::Stored).is_ok());
    let mut bytes = writer.finish().unwrap_or_default();
    replace_all(&mut bytes, b"x2", b"x1");
    assert_eq!(read(&bytes).err(), Some(ArchiveError::DuplicateEntry("x1".into())));
}

#[test]
fn reader_rejects_compression_bombs() {
    let mut writer = ArchiveWriter::new();
    let zeros = vec![0u8; 8 * 1024 * 1024];
    assert!(writer.add_file(&path("zeros.bin"), &zeros, CompressionMethod::Deflated).is_ok());
    let bytes = writer.finish().unwrap_or_default();
    assert!(matches!(read(&bytes), Err(ArchiveError::LimitExceeded { limit: "compression ratio limit", .. })));
}

#[test]
fn reader_detects_corrupted_data() {
    let mut writer = ArchiveWriter::new();
    assert!(writer.add_file(&path("data.txt"), b"hello world", CompressionMethod::Stored).is_ok());
    let mut bytes = writer.finish().unwrap_or_default();
    replace_all(&mut bytes, b"hello", b"jello");
    assert_eq!(read(&bytes).err(), Some(ArchiveError::ChecksumMismatch("data.txt".into())));
}

#[test]
fn reader_rejects_truncation_and_garbage() {
    let bytes = sample_archive();
    assert!(read(&bytes[..bytes.len() - 5]).is_err());
    assert!(read(&bytes[bytes.len() / 2..]).is_err());
    assert_eq!(read(b"definitely not a zip file at all").err(), Some(ArchiveError::NotAnArchive));
}

#[test]
fn external_tools_accept_written_archive() {
    let directory = std::env::temp_dir().join(format!("modulus-archive-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap_or_else(|error| panic!("{error}"));
    let file = directory.join("sample.jar");
    std::fs::write(&file, sample_archive()).unwrap_or_else(|error| panic!("{error}"));
    let mut checked = 0;
    if let Ok(output) = Command::new("unzip").arg("-t").arg(&file).output() {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
        checked += 1;
    }
    if let Ok(output) = Command::new("jar").arg("tf").arg(&file).output() {
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert!(String::from_utf8_lossy(&output.stdout).contains("demo/Shapes.class"));
        checked += 1;
    }
    let _ = std::fs::remove_dir_all(&directory);
    assert!(checked > 0, "neither unzip nor jar is installed");
}

#[test]
#[ignore = "needs MODULUS_JAR_CORPUS pointing at a directory of .jar files"]
fn reads_every_entry_of_real_jars() {
    let root = std::env::var("MODULUS_JAR_CORPUS").unwrap_or_default();
    let mut total = 0;
    for entry in std::fs::read_dir(&root).unwrap_or_else(|error| panic!("{root}: {error}")).flatten() {
        if entry.path().extension().is_none_or(|extension| extension != "jar") {
            continue;
        }
        let bytes = std::fs::read(entry.path()).unwrap_or_default();
        let reader = ArchiveReader::new(&bytes, ReadLimits::DEPENDENCY)
            .unwrap_or_else(|error| panic!("{}: {error}", entry.path().display()));
        for file in reader.files() {
            reader.read(file).unwrap_or_else(|error| panic!("{}: {error}", entry.path().display()));
            total += 1;
        }
    }
    println!("read {total} entries");
    assert!(total > 0);
}
