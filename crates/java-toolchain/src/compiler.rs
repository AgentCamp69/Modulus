use std::fmt;
use std::sync::Arc;

use crate::{Diagnostic, JavaRelease, Severity};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceUnit {
    pub path: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ClassPathArchive {
    pub id: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Debug, Clone)]
pub struct CompileRequest {
    pub release: JavaRelease,
    pub sources: Vec<SourceUnit>,
    pub class_path: Vec<ClassPathArchive>,
    pub debug_info: bool,
    pub parameter_names: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct CompileOutput {
    pub successful: bool,
    pub diagnostics: Vec<Diagnostic>,
    pub files: Vec<CompiledFile>,
}

impl CompileOutput {
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompilerError {
    UnsupportedRelease(JavaRelease),
    PlatformUnavailable(JavaRelease),
    InvalidSourcePath(String),
    Backend(String),
}

impl fmt::Display for CompilerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedRelease(release) => write!(f, "compiler backend does not support {release}"),
            Self::PlatformUnavailable(release) => write!(f, "no {release} platform archive is loaded"),
            Self::InvalidSourcePath(path) => write!(f, "invalid source path {path:?}"),
            Self::Backend(message) => write!(f, "compiler backend failed: {message}"),
        }
    }
}

impl std::error::Error for CompilerError {}

pub trait JavaCompiler {
    fn name(&self) -> &str;

    fn supports(&self, release: JavaRelease) -> bool;

    fn compile(&mut self, request: &CompileRequest) -> Result<CompileOutput, CompilerError>;
}

pub fn validate_source_path(path: &str) -> Result<(), CompilerError> {
    let well_formed = path.ends_with(".java")
        && !path.starts_with('/')
        && !path.contains('\\')
        && path.split('/').all(|segment| !segment.is_empty() && segment != "." && segment != "..");
    if well_formed { Ok(()) } else { Err(CompilerError::InvalidSourcePath(path.to_owned())) }
}
