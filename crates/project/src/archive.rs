use modulus_archive::{ArchivePath, ArchiveReader, ArchiveWriter, CompressionMethod, ReadLimits};

use crate::{CONFIG_FILE, ProjectError, ProjectFiles};

pub const MAX_PROJECT_FILES: usize = 5_000;
pub const MAX_PROJECT_BYTES: u64 = 64 * 1024 * 1024;

const PROJECT_LIMITS: ReadLimits = ReadLimits {
    max_entries: MAX_PROJECT_FILES + 1_000,
    max_entry_size: 32 * 1024 * 1024,
    max_total_size: MAX_PROJECT_BYTES,
    max_compression_ratio: 200,
};

fn skipped(path: &str) -> bool {
    path.split('/').any(|segment| matches!(segment, "__MACOSX" | ".git" | ".gradle" | "build" | ".DS_Store"))
}

pub fn import_archive(bytes: &[u8]) -> Result<ProjectFiles, ProjectError> {
    let reader = ArchiveReader::new(bytes, PROJECT_LIMITS)?;
    let paths: Vec<&str> = reader.files().map(|entry| entry.path.as_str()).filter(|path| !skipped(path)).collect();
    let prefix = if paths.contains(&CONFIG_FILE) {
        String::new()
    } else {
        let roots: Vec<&str> = paths.iter().filter_map(|path| path.strip_suffix(&format!("/{CONFIG_FILE}"))).filter(|root| !root.contains('/')).collect();
        match roots.as_slice() {
            [root] => format!("{root}/"),
            _ => return Err(ProjectError::MissingConfig),
        }
    };
    let mut files = ProjectFiles::new();
    let mut total = 0u64;
    for entry in reader.files() {
        let path = entry.path.as_str();
        if skipped(path) {
            continue;
        }
        let Some(relative) = path.strip_prefix(&prefix) else { continue };
        if files.len() >= MAX_PROJECT_FILES {
            return Err(ProjectError::TooLarge(format!("more than {MAX_PROJECT_FILES} files")));
        }
        total += entry.size;
        if total > MAX_PROJECT_BYTES {
            return Err(ProjectError::TooLarge("the archive's contents".into()));
        }
        files.insert(relative.to_owned(), reader.read(entry)?);
    }
    Ok(files)
}

pub fn export_archive(files: &ProjectFiles) -> Result<Vec<u8>, ProjectError> {
    let mut writer = ArchiveWriter::new();
    for (path, bytes) in files {
        writer.add_file(&ArchivePath::new(path.as_str())?, bytes, CompressionMethod::Deflated)?;
    }
    Ok(writer.finish()?)
}

pub fn validate_project_path(path: &str) -> Result<(), ProjectError> {
    let checked = ArchivePath::new(path)?;
    if checked.is_directory() || skipped(path) {
        return Err(ProjectError::InvalidConfig(format!("{path} cannot be stored in a project")));
    }
    Ok(())
}
