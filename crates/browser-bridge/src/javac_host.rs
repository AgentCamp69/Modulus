use std::collections::HashSet;

use js_sys::{Array, Uint8Array};
use modulus_java_toolchain::{
    CompileOutput, CompileRequest, CompiledFile, CompilerError, Diagnostic, JavaCompiler, JavaRelease, Severity,
    SourceSpan,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;

#[wasm_bindgen(typescript_custom_section)]
const JAVAC_HOST_TYPES: &str = r#"
export interface JavacHost {
    hasPlatform(release: number): boolean;
    usePlatform(release: number): void;
    hasClassPathArchive(id: string): boolean;
    addClassPathArchive(id: string, bytes: Uint8Array): void;
    retainClassPathArchives(ids: string[]): void;
    compile(requestJson: string): string;
    outputFile(path: string): Uint8Array;
}
"#;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "JavacHost")]
    pub type JavacHost;

    #[wasm_bindgen(method, js_name = hasPlatform)]
    fn has_platform(this: &JavacHost, release: u16) -> bool;

    #[wasm_bindgen(method, catch, js_name = usePlatform)]
    fn use_platform(this: &JavacHost, release: u16) -> Result<(), JsValue>;

    #[wasm_bindgen(method, js_name = hasClassPathArchive)]
    fn has_class_path_archive(this: &JavacHost, id: &str) -> bool;

    #[wasm_bindgen(method, catch, js_name = addClassPathArchive)]
    fn add_class_path_archive(this: &JavacHost, id: &str, bytes: Uint8Array) -> Result<(), JsValue>;

    #[wasm_bindgen(method, js_name = retainClassPathArchives)]
    fn retain_class_path_archives(this: &JavacHost, ids: Array);

    #[wasm_bindgen(method, catch)]
    fn compile(this: &JavacHost, request_json: &str) -> Result<String, JsValue>;

    #[wasm_bindgen(method, catch, js_name = outputFile)]
    fn output_file(this: &JavacHost, path: &str) -> Result<Uint8Array, JsValue>;
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HostCompileRequest<'a> {
    release: u16,
    debug_info: bool,
    parameter_names: bool,
    sources: Vec<HostSource<'a>>,
}

#[derive(Serialize)]
struct HostSource<'a> {
    path: &'a str,
    text: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostCompileResult {
    successful: bool,
    diagnostics: Vec<HostDiagnostic>,
    output_paths: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostDiagnostic {
    severity: String,
    code: Option<String>,
    message: String,
    file: Option<String>,
    line: i64,
    column: i64,
    start_position: i64,
    end_position: i64,
}

impl From<HostDiagnostic> for Diagnostic {
    fn from(diagnostic: HostDiagnostic) -> Self {
        let position = |value: i64| u32::try_from(value).ok();
        let span = match (position(diagnostic.line), position(diagnostic.column)) {
            (Some(line), Some(column)) if line > 0 => Some(SourceSpan {
                line,
                column,
                start: position(diagnostic.start_position).unwrap_or(0),
                end: position(diagnostic.end_position).unwrap_or(0),
            }),
            _ => None,
        };
        Diagnostic {
            severity: Severity::parse(&diagnostic.severity),
            code: diagnostic.code,
            message: diagnostic.message,
            file: diagnostic.file,
            span,
        }
    }
}

pub struct TeaVmJavac {
    host: JavacHost,
}

impl TeaVmJavac {
    pub fn new(host: JavacHost) -> Self {
        Self { host }
    }

    fn sync_class_path(&self, request: &CompileRequest) -> Result<(), CompilerError> {
        let wanted: HashSet<&str> = request.class_path.iter().map(|archive| archive.id.as_str()).collect();
        let ids: Array = wanted.iter().map(|id| JsValue::from_str(id)).collect();
        self.host.retain_class_path_archives(ids);
        for archive in &request.class_path {
            if !self.host.has_class_path_archive(&archive.id) {
                self.host
                    .add_class_path_archive(&archive.id, Uint8Array::from(&archive.bytes[..]))
                    .map_err(|error| backend_error("loading classpath archive", &error))?;
            }
        }
        Ok(())
    }
}

impl JavaCompiler for TeaVmJavac {
    fn name(&self) -> &str {
        "openjdk-javac-teavm"
    }

    fn supports(&self, release: JavaRelease) -> bool {
        self.host.has_platform(release.number())
    }

    fn compile(&mut self, request: &CompileRequest) -> Result<CompileOutput, CompilerError> {
        if !self.supports(request.release) {
            return Err(CompilerError::PlatformUnavailable(request.release));
        }
        self.host
            .use_platform(request.release.number())
            .map_err(|error| backend_error("selecting platform", &error))?;
        self.sync_class_path(request)?;
        let host_request = HostCompileRequest {
            release: request.release.number(),
            debug_info: request.debug_info,
            parameter_names: request.parameter_names,
            sources: request.sources.iter().map(|s| HostSource { path: &s.path, text: &s.text }).collect(),
        };
        let request_json = serde_json::to_string(&host_request).map_err(|e| CompilerError::Backend(e.to_string()))?;
        let result_json = self.host.compile(&request_json).map_err(|error| backend_error("compiling", &error))?;
        let result: HostCompileResult = serde_json::from_str(&result_json)
            .map_err(|error| CompilerError::Backend(format!("malformed compiler result: {error}")))?;
        let mut files = Vec::with_capacity(result.output_paths.len());
        for path in result.output_paths {
            let bytes = self.host.output_file(&path).map_err(|error| backend_error("reading output", &error))?;
            files.push(CompiledFile { path, bytes: bytes.to_vec() });
        }
        Ok(CompileOutput {
            successful: result.successful,
            diagnostics: result.diagnostics.into_iter().map(Diagnostic::from).collect(),
            files,
        })
    }
}

fn backend_error(action: &str, error: &JsValue) -> CompilerError {
    let detail = error
        .dyn_ref::<js_sys::Error>()
        .map(|error| String::from(error.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"));
    CompilerError::Backend(format!("{action}: {detail}"))
}
