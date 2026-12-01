use modulus_java_toolchain::{
    CompileOutput, CompiledFile, Diagnostic, JavaRelease, OutputProblem, Severity, validate_source_path, verify_output,
};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/../classfile/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|error| panic!("reading {path}: {error}"))
}

fn output_with(path: &str, bytes: Vec<u8>) -> CompileOutput {
    CompileOutput { successful: true, diagnostics: Vec::new(), files: vec![CompiledFile { path: path.into(), bytes }] }
}

#[test]
fn accepts_matching_release() {
    let output = output_with("demo/Shapes.class", fixture("Shapes.class"));
    assert!(verify_output(&output, JavaRelease::Java21).is_empty());
}

#[test]
fn flags_release_mismatch() {
    let output = output_with("demo/Shapes.class", fixture("Shapes.class"));
    assert_eq!(
        verify_output(&output, JavaRelease::Java25),
        [OutputProblem::WrongVersion { path: "demo/Shapes.class".into(), found: 65, expected: 69 }]
    );
}

#[test]
fn flags_misplaced_class() {
    let output = output_with("other/Shapes.class", fixture("Shapes.class"));
    assert!(matches!(verify_output(&output, JavaRelease::Java21)[..], [OutputProblem::NameMismatch { .. }]));
}

#[test]
fn flags_corrupt_class_and_inconsistent_success() {
    let mut output = output_with("demo/Shapes.class", b"\xca\xfe".to_vec());
    output.diagnostics.push(Diagnostic {
        severity: Severity::Error,
        code: None,
        message: "boom".into(),
        file: None,
        span: None,
    });
    let problems = verify_output(&output, JavaRelease::Java21);
    assert_eq!(problems.len(), 2);
    assert_eq!(problems[0], OutputProblem::SucceededWithErrors);
}

#[test]
fn source_paths_must_be_relative_java_files() {
    assert!(validate_source_path("com/example/Mod.java").is_ok());
    for bad in ["/abs/Mod.java", "../Mod.java", "a//Mod.java", "a/./Mod.java", "Mod.txt", "a\\Mod.java"] {
        assert!(validate_source_path(bad).is_err(), "{bad}");
    }
}
