use std::fmt;

use crate::ArchiveError;

const MAX_PATH_LENGTH: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ArchivePath(String);

impl ArchivePath {
    pub fn new(path: impl Into<String>) -> Result<Self, ArchiveError> {
        let path = path.into();
        match unsafe_reason(&path) {
            Some(reason) => Err(ArchiveError::UnsafePath { path, reason }),
            None => Ok(Self(path)),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_directory(&self) -> bool {
        self.0.ends_with('/')
    }

    pub fn extension(&self) -> Option<&str> {
        let file_name = self.0.rsplit('/').next()?;
        file_name.rsplit_once('.').map(|(_, extension)| extension)
    }
}

impl fmt::Display for ArchivePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ArchivePath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

fn unsafe_reason(path: &str) -> Option<&'static str> {
    if path.is_empty() {
        return Some("empty path");
    }
    if path.len() > MAX_PATH_LENGTH {
        return Some("path too long");
    }
    if path.starts_with('/') {
        return Some("absolute path");
    }
    if path.contains('\\') {
        return Some("backslash separator");
    }
    if path.chars().any(|c| c.is_control()) {
        return Some("control character");
    }
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    let mut segments = trimmed.split('/').peekable();
    if segments.peek().is_some_and(|first| first.len() == 2 && first.ends_with(':')) {
        return Some("drive prefix");
    }
    for segment in segments {
        match segment {
            "" => return Some("empty path segment"),
            "." | ".." => return Some("relative path segment"),
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::ArchivePath;

    #[test]
    fn accepts_ordinary_paths() {
        for path in ["fabric.mod.json", "com/example/Mod.class", "assets/modid/", "META-INF/MANIFEST.MF"] {
            assert!(ArchivePath::new(path).is_ok(), "{path}");
        }
    }

    #[test]
    fn rejects_escaping_and_ambiguous_paths() {
        for path in ["", "/etc/passwd", "../evil", "a/../../evil", "a//b", "./a", "a\\b", "C:/x", "a/\0b", "a/./b"] {
            assert!(ArchivePath::new(path).is_err(), "{path:?}");
        }
    }

    #[test]
    fn reports_extension() {
        let path = ArchivePath::new("com/example/Mod.class").ok();
        assert_eq!(path.as_ref().and_then(ArchivePath::extension), Some("class"));
    }
}
