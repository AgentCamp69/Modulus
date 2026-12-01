use std::path::{Path, PathBuf};
use std::process::Command;

use modulus_java_toolchain::{
    CompileOutput, CompileRequest, CompiledFile, CompilerError, Diagnostic, JavaCompiler, JavaRelease, Severity,
    SourceSpan,
};

pub struct HostJavac {
    javac: PathBuf,
    scratch: PathBuf,
    runs: usize,
}

impl HostJavac {
    pub fn locate(label: &str) -> Self {
        let javac = std::env::var_os("MODULUS_HOST_JAVAC")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/usr/lib/jvm/java-25-openjdk/bin/javac"));
        assert!(javac.exists(), "host javac not found at {}; set MODULUS_HOST_JAVAC", javac.display());
        let scratch = std::env::temp_dir().join(format!("modulus-core-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        Self { javac, scratch, runs: 0 }
    }
}

impl Drop for HostJavac {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

impl JavaCompiler for HostJavac {
    fn name(&self) -> &str {
        "host-javac"
    }

    fn supports(&self, _release: JavaRelease) -> bool {
        true
    }

    fn compile(&mut self, request: &CompileRequest) -> Result<CompileOutput, CompilerError> {
        self.runs += 1;
        let run = self.scratch.join(self.runs.to_string());
        let sources = run.join("src");
        let output = run.join("out");
        let io = |error: std::io::Error| CompilerError::Backend(error.to_string());
        std::fs::create_dir_all(&output).map_err(io)?;
        let mut command = Command::new(&self.javac);
        command.arg("--release").arg(request.release.number().to_string()).arg("-proc:none").arg("-d").arg(&output);
        if request.debug_info {
            command.arg("-g");
        }
        if request.parameter_names {
            command.arg("-parameters");
        }
        let mut class_path = Vec::new();
        for (index, archive) in request.class_path.iter().enumerate() {
            let jar = run.join(format!("cp{index}.jar"));
            std::fs::write(&jar, &archive.bytes).map_err(io)?;
            class_path.push(jar);
        }
        if !class_path.is_empty() {
            command.arg("-cp").arg(std::env::join_paths(&class_path).map_err(|e| CompilerError::Backend(e.to_string()))?);
        }
        for source in &request.sources {
            let file = sources.join(&source.path);
            std::fs::create_dir_all(file.parent().unwrap_or(&sources)).map_err(io)?;
            std::fs::write(&file, &source.text).map_err(io)?;
            command.arg(&file);
        }
        let result = command.output().map_err(io)?;
        let stderr = String::from_utf8_lossy(&result.stderr);
        let diagnostics = parse_diagnostics(&stderr, &sources);
        let mut files = Vec::new();
        if result.status.success() {
            collect(&output, &output, &mut files).map_err(io)?;
            files.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Ok(CompileOutput { successful: result.status.success(), diagnostics, files })
    }
}

fn parse_diagnostics(stderr: &str, sources: &Path) -> Vec<Diagnostic> {
    let prefix = format!("{}/", sources.display());
    stderr
        .lines()
        .filter_map(|line| {
            let line = line.strip_prefix(&prefix)?;
            let (file, rest) = line.split_once(':')?;
            let (number, rest) = rest.split_once(": ")?;
            let (kind, message) = rest.split_once(": ")?;
            let severity = match kind {
                "error" => Severity::Error,
                "warning" => Severity::Warning,
                _ => return None,
            };
            Some(Diagnostic {
                severity,
                code: None,
                message: message.to_owned(),
                file: Some(file.to_owned()),
                span: number.parse().ok().map(|line| SourceSpan { line, column: 0, start: 0, end: 0 }),
            })
        })
        .collect()
}

fn collect(root: &Path, directory: &Path, into: &mut Vec<CompiledFile>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(root, &path, into)?;
        } else {
            let relative = path.strip_prefix(root).map_err(std::io::Error::other)?;
            into.push(CompiledFile { path: relative.to_string_lossy().replace('\\', "/"), bytes: std::fs::read(&path)? });
        }
    }
    Ok(())
}
