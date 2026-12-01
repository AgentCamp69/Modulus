use std::fmt;

use modulus_build_validator::{Expectations, Finding, ValidationReport, validate_mod_jar};
use modulus_jar_builder::{JarBuildError, JarContents};
use modulus_java_toolchain::{
    ClassPathArchive, CompileRequest, CompiledFile, CompilerError, Diagnostic, JavaCompiler, JavaRelease,
    OutputProblem, Severity, SourceUnit, validate_source_path, verify_output,
};

use crate::{BuildMonitor, BuildStage};

#[derive(Debug, Clone)]
pub struct Resource {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct BuildRequest {
    pub mod_id: String,
    pub release: JavaRelease,
    pub sources: Vec<SourceUnit>,
    pub resources: Vec<Resource>,
    pub class_path: Vec<ClassPathArchive>,
    pub manifest_attributes: Vec<(String, String)>,
    pub debug_info: bool,
    pub parameter_names: bool,
}

#[derive(Debug)]
pub struct BuildArtifact {
    pub jar: Vec<u8>,
    pub diagnostics: Vec<Diagnostic>,
    pub classes: Vec<String>,
    pub validation: ValidationReport,
}

#[derive(Debug)]
pub enum BuildFailure {
    Cancelled { stage: BuildStage },
    InvalidRequest(String),
    Compiler(CompilerError),
    CompilationErrors { diagnostics: Vec<Diagnostic> },
    InvalidBytecode { problems: Vec<OutputProblem>, diagnostics: Vec<Diagnostic> },
    Packaging(JarBuildError),
    ValidationFailed { findings: Vec<Finding>, diagnostics: Vec<Diagnostic> },
}

impl BuildFailure {
    pub fn stage(&self) -> BuildStage {
        match self {
            Self::Cancelled { stage } => *stage,
            Self::InvalidRequest(_) => BuildStage::Prepare,
            Self::Compiler(_) | Self::CompilationErrors { .. } => BuildStage::Compile,
            Self::InvalidBytecode { .. } => BuildStage::VerifyBytecode,
            Self::Packaging(_) => BuildStage::Package,
            Self::ValidationFailed { .. } => BuildStage::Validate,
        }
    }
}

impl fmt::Display for BuildFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled { stage } => write!(f, "build cancelled before {}", stage.id()),
            Self::InvalidRequest(reason) => write!(f, "invalid build request: {reason}"),
            Self::Compiler(error) => error.fmt(f),
            Self::CompilationErrors { diagnostics } => {
                let errors = diagnostics.iter().filter(|d| d.severity == Severity::Error).count();
                write!(f, "compilation failed with {errors} error(s)")
            }
            Self::InvalidBytecode { problems, .. } => write!(f, "compiler produced invalid bytecode ({} problem(s))", problems.len()),
            Self::Packaging(error) => write!(f, "packaging failed: {error}"),
            Self::ValidationFailed { findings, .. } => write!(f, "the built JAR failed validation ({} finding(s))", findings.len()),
        }
    }
}

impl std::error::Error for BuildFailure {}

pub fn run_build(
    compiler: &mut dyn JavaCompiler,
    request: &BuildRequest,
    monitor: &mut dyn BuildMonitor,
) -> Result<BuildArtifact, BuildFailure> {
    enter(monitor, BuildStage::Prepare)?;
    check_request(compiler, request)?;

    enter(monitor, BuildStage::Compile)?;
    let compile_request = CompileRequest {
        release: request.release,
        sources: request.sources.clone(),
        class_path: request.class_path.clone(),
        debug_info: request.debug_info,
        parameter_names: request.parameter_names,
    };
    let output = compiler.compile(&compile_request).map_err(BuildFailure::Compiler)?;
    if !output.successful {
        return Err(BuildFailure::CompilationErrors { diagnostics: output.diagnostics });
    }

    enter(monitor, BuildStage::VerifyBytecode)?;
    let problems = verify_output(&output, request.release);
    if !problems.is_empty() {
        return Err(BuildFailure::InvalidBytecode { problems, diagnostics: output.diagnostics });
    }

    enter(monitor, BuildStage::Package)?;
    let classes: Vec<String> = output.files.iter().map(|file| file.path.clone()).collect();
    let jar = package(request, output.files).map_err(BuildFailure::Packaging)?;

    enter(monitor, BuildStage::Validate)?;
    let validation = validate_mod_jar(
        &jar,
        &Expectations { java_release: request.release.number(), mod_id: Some(&request.mod_id), required_classes: &[] },
    );
    let diagnostics = output.diagnostics;
    if !validation.passed() {
        return Err(BuildFailure::ValidationFailed { findings: validation.findings, diagnostics });
    }
    Ok(BuildArtifact { jar, diagnostics, classes, validation })
}

fn enter(monitor: &mut dyn BuildMonitor, stage: BuildStage) -> Result<(), BuildFailure> {
    if monitor.is_cancelled() {
        return Err(BuildFailure::Cancelled { stage });
    }
    monitor.stage_started(stage);
    Ok(())
}

fn check_request(compiler: &dyn JavaCompiler, request: &BuildRequest) -> Result<(), BuildFailure> {
    if !compiler.supports(request.release) {
        return Err(BuildFailure::Compiler(CompilerError::UnsupportedRelease(request.release)));
    }
    if request.sources.is_empty() {
        return Err(BuildFailure::InvalidRequest("the project has no Java sources".into()));
    }
    for source in &request.sources {
        validate_source_path(&source.path).map_err(|error| BuildFailure::InvalidRequest(error.to_string()))?;
    }
    let mut ids = std::collections::HashSet::new();
    for archive in &request.class_path {
        if !ids.insert(archive.id.as_str()) {
            return Err(BuildFailure::InvalidRequest(format!("classpath archive {} is listed twice", archive.id)));
        }
    }
    Ok(())
}

fn package(request: &BuildRequest, classes: Vec<CompiledFile>) -> Result<Vec<u8>, JarBuildError> {
    let mut contents = JarContents::new();
    for class in classes {
        contents.add_class(&class.path, class.bytes)?;
    }
    for resource in &request.resources {
        contents.add_resource(&resource.path, resource.bytes.clone())?;
    }
    for (name, value) in &request.manifest_attributes {
        contents.set_manifest_attribute(name, value);
    }
    contents.build()
}

