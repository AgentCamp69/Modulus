mod support;

use std::sync::Arc;

use modulus_archive::{ArchivePath, ArchiveReader, ArchiveWriter, CompressionMethod, ReadLimits};
use modulus_core::{BuildFailure, BuildMonitor, BuildRequest, BuildStage, Resource, SilentMonitor, run_build};
use modulus_java_toolchain::{ClassPathArchive, CompileRequest, JavaCompiler, JavaRelease, SourceUnit};
use support::host_javac::HostJavac;

const LOADER_API: &str = "package net.fabricmc.api;\n\n@FunctionalInterface\npublic interface ModInitializer {\n    void onInitialize();\n}\n";

const EXAMPLE_MOD: &str = r#"package com.example.modulus;

import java.util.List;
import net.fabricmc.api.ModInitializer;

public final class ExampleMod implements ModInitializer {
    public static final String MOD_ID = "modulus_example";

    record Greeting(String target) {}

    @Override
    public void onInitialize() {
        List.of(new Greeting("world")).forEach(g -> System.out.println("Hello, " + g.target()));
    }
}
"#;

fn metadata(entrypoint: &str) -> Resource {
    let json = format!(
        r#"{{"schemaVersion": 1, "id": "modulus_example", "version": "1.0.0", "entrypoints": {{"main": ["{entrypoint}"]}}}}"#
    );
    Resource { path: "fabric.mod.json".into(), bytes: json.into_bytes() }
}

fn loader_api_jar(compiler: &mut HostJavac) -> ClassPathArchive {
    let output = compiler
        .compile(&CompileRequest {
            release: JavaRelease::Java21,
            sources: vec![SourceUnit { path: "net/fabricmc/api/ModInitializer.java".into(), text: LOADER_API.into() }],
            class_path: Vec::new(),
            debug_info: false,
            parameter_names: false,
        })
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(output.successful, "{:?}", output.diagnostics);
    let mut writer = ArchiveWriter::new();
    for file in output.files {
        let path = ArchivePath::new(file.path).unwrap_or_else(|error| panic!("{error}"));
        writer.add_file(&path, &file.bytes, CompressionMethod::Deflated).unwrap_or_else(|error| panic!("{error}"));
    }
    ClassPathArchive { id: "fabric-loader-api".into(), bytes: Arc::from(writer.finish().unwrap_or_default()) }
}

fn request(compiler: &mut HostJavac, release: JavaRelease, source: &str, entrypoint: &str) -> BuildRequest {
    BuildRequest {
        mod_id: "modulus_example".into(),
        release,
        sources: vec![SourceUnit { path: "com/example/modulus/ExampleMod.java".into(), text: source.into() }],
        resources: vec![
            metadata(entrypoint),
            Resource { path: "assets/modulus_example/lang/en_us.json".into(), bytes: b"{}".to_vec() },
        ],
        class_path: vec![loader_api_jar(compiler)],
        manifest_attributes: vec![("Fabric-Minecraft-Version".into(), "1.21.1".into())],
        debug_info: true,
        parameter_names: true,
        output_mapping: None,
    }
}

#[derive(Default)]
struct RecordingMonitor {
    stages: Vec<BuildStage>,
    cancel_after: Option<BuildStage>,
}

impl BuildMonitor for RecordingMonitor {
    fn stage_started(&mut self, stage: BuildStage) {
        self.stages.push(stage);
    }

    fn is_cancelled(&self) -> bool {
        self.cancel_after.is_some_and(|stage| self.stages.contains(&stage))
    }
}

#[test]
fn builds_valid_fabric_jar_for_each_release() {
    for release in JavaRelease::ALL {
        let mut compiler = HostJavac::locate(&format!("valid{}", release.number()));
        let request = request(&mut compiler, release, EXAMPLE_MOD, "com.example.modulus.ExampleMod");
        let mut monitor = RecordingMonitor::default();
        let artifact = run_build(&mut compiler, &request, &mut monitor).unwrap_or_else(|failure| panic!("{failure}"));
        assert_eq!(monitor.stages, BuildStage::ALL);
        assert!(artifact.validation.findings.is_empty(), "{:?}", artifact.validation.findings);
        assert_eq!(
            artifact.classes,
            ["com/example/modulus/ExampleMod$Greeting.class", "com/example/modulus/ExampleMod.class"]
        );
        let reader = ArchiveReader::new(&artifact.jar, ReadLimits::UNTRUSTED_PROJECT).unwrap_or_else(|e| panic!("{e}"));
        assert!(reader.find("net/fabricmc/api/ModInitializer.class").is_none(), "classpath leaked into the jar");
        assert!(reader.find("assets/modulus_example/lang/en_us.json").is_some());
        let class = reader.find("com/example/modulus/ExampleMod.class").map(|e| reader.read(e));
        let bytes = class.and_then(Result::ok).unwrap_or_default();
        assert_eq!(u16::from_be_bytes([bytes[6], bytes[7]]), release.number() + 44);
    }
}

#[test]
fn reports_compilation_errors_with_locations() {
    let mut compiler = HostJavac::locate("errors");
    let broken = EXAMPLE_MOD.replace("\"Hello, \" + g.target()", "g.target() * 2");
    let request = request(&mut compiler, JavaRelease::Java21, &broken, "com.example.modulus.ExampleMod");
    match run_build(&mut compiler, &request, &mut SilentMonitor) {
        Err(BuildFailure::CompilationErrors { diagnostics }) => {
            assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
            assert_eq!(diagnostics[0].file.as_deref(), Some("com/example/modulus/ExampleMod.java"));
            assert_eq!(diagnostics[0].span.map(|span| span.line), Some(13));
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn stops_when_cancelled_between_stages() {
    let mut compiler = HostJavac::locate("cancel");
    let request = request(&mut compiler, JavaRelease::Java21, EXAMPLE_MOD, "com.example.modulus.ExampleMod");
    let mut monitor = RecordingMonitor { cancel_after: Some(BuildStage::Compile), ..RecordingMonitor::default() };
    match run_build(&mut compiler, &request, &mut monitor) {
        Err(BuildFailure::Cancelled { stage }) => assert_eq!(stage, BuildStage::VerifyBytecode),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(monitor.stages, [BuildStage::Prepare, BuildStage::Compile]);
}

#[test]
fn rejects_jar_that_fails_validation() {
    let mut compiler = HostJavac::locate("invalid");
    let request = request(&mut compiler, JavaRelease::Java21, EXAMPLE_MOD, "com.example.modulus.ExampleMod$Greeting");
    match run_build(&mut compiler, &request, &mut SilentMonitor) {
        Err(failure @ BuildFailure::ValidationFailed { .. }) => {
            assert_eq!(failure.stage(), BuildStage::Validate);
            let BuildFailure::ValidationFailed { findings, .. } = failure else { unreachable!() };
            assert!(findings[0].message.contains("does not implement net/fabricmc/api/ModInitializer"), "{findings:?}");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn rejects_unsafe_requests_before_compiling() {
    let mut compiler = HostJavac::locate("unsafe");
    let mut request = request(&mut compiler, JavaRelease::Java21, EXAMPLE_MOD, "com.example.modulus.ExampleMod");
    request.sources[0].path = "../outside/ExampleMod.java".into();
    let failure = run_build(&mut compiler, &request, &mut SilentMonitor).err();
    assert_eq!(failure.map(|f| f.stage()), Some(BuildStage::Prepare));
    request.sources.clear();
    assert!(matches!(run_build(&mut compiler, &request, &mut SilentMonitor), Err(BuildFailure::InvalidRequest(_))));
}
