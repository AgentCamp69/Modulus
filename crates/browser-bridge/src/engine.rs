use std::collections::BTreeMap;
use std::sync::Arc;

use modulus_core::{BuildMonitor, BuildRequest, BuildStage, Resource, run_build};
use modulus_java_toolchain::{ClassPathArchive, JavaRelease, SourceUnit};
use serde::Deserialize;
use wasm_bindgen::prelude::*;

use crate::environment::EnvironmentBuilder;
use crate::javac_host::{JavacHost, TeaVmJavac};
use modulus_environment::DevelopmentEnvironment;
use crate::summary::BuildSummary;

#[wasm_bindgen(typescript_custom_section)]
const BUILD_MONITOR_TYPES: &str = r#"
export interface BuildMonitorHost {
    stageStarted(stage: string, index: number, count: number): void;
    isCancelled(): boolean;
}
"#;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "BuildMonitorHost")]
    pub type BuildMonitorHost;

    #[wasm_bindgen(method, js_name = stageStarted)]
    pub(crate) fn stage_started(this: &BuildMonitorHost, stage: &str, index: usize, count: usize);

    #[wasm_bindgen(method, js_name = isCancelled)]
    pub(crate) fn is_cancelled(this: &BuildMonitorHost) -> bool;
}

struct JsMonitor<'a>(&'a BuildMonitorHost);

impl BuildMonitor for JsMonitor<'_> {
    fn stage_started(&mut self, stage: BuildStage) {
        self.0.stage_started(stage.id(), stage.ordinal(), BuildStage::ALL.len());
    }

    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectBuild {
    mod_id: String,
    java_release: u16,
    debug_info: bool,
    parameter_names: bool,
    #[serde(default)]
    manifest: Vec<(String, String)>,
    sources: Vec<ProjectSource>,
    class_path: Vec<String>,
    #[serde(default)]
    use_environment: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectSource {
    path: String,
    text: String,
}

#[wasm_bindgen]
pub struct BuildOutcome {
    summary: String,
    jar: Option<Vec<u8>>,
}

#[wasm_bindgen]
impl BuildOutcome {
    #[wasm_bindgen(getter)]
    pub fn summary(&self) -> String {
        self.summary.clone()
    }

    #[wasm_bindgen(js_name = takeJar)]
    pub fn take_jar(&mut self) -> Option<Vec<u8>> {
        self.jar.take()
    }
}

#[wasm_bindgen]
pub struct Engine {
    compiler: TeaVmJavac,
    environment: Option<DevelopmentEnvironment>,
    class_path: BTreeMap<String, Arc<[u8]>>,
    resources: BTreeMap<String, Vec<u8>>,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(host: JavacHost) -> Engine {
        Engine { compiler: TeaVmJavac::new(host), environment: None, class_path: BTreeMap::new(), resources: BTreeMap::new() }
    }

    #[wasm_bindgen(js_name = setClassPathArchive)]
    pub fn set_class_path_archive(&mut self, id: String, bytes: Vec<u8>) {
        self.class_path.insert(id, Arc::from(bytes));
    }

    #[wasm_bindgen(js_name = removeClassPathArchive)]
    pub fn remove_class_path_archive(&mut self, id: &str) {
        self.class_path.remove(id);
    }

    #[wasm_bindgen(js_name = classPathArchiveIds)]
    pub fn class_path_archive_ids(&self) -> Vec<String> {
        self.class_path.keys().cloned().collect()
    }

    #[wasm_bindgen(js_name = installEnvironment)]
    pub fn install_environment(&mut self, builder: EnvironmentBuilder, monitor: &BuildMonitorHost) -> Result<String, JsError> {
        self.environment = None;
        let (environment, summary) = builder.assemble(monitor)?;
        self.environment = Some(environment);
        Ok(summary)
    }

    #[wasm_bindgen(js_name = setResource)]
    pub fn set_resource(&mut self, path: String, bytes: Vec<u8>) {
        self.resources.insert(path, bytes);
    }

    #[wasm_bindgen(js_name = clearResources)]
    pub fn clear_resources(&mut self) {
        self.resources.clear();
    }

    pub fn build(&mut self, project_json: &str, monitor: &BuildMonitorHost) -> Result<BuildOutcome, JsError> {
        let project: ProjectBuild = serde_json::from_str(project_json)?;
        let release = JavaRelease::from_number(project.java_release)
            .ok_or_else(|| JsError::new(&format!("unsupported Java release {}", project.java_release)))?;
        let mut class_path: Vec<ClassPathArchive> = Vec::new();
        let mut output_mapping = None;
        if project.use_environment {
            let environment = self.environment.as_ref().ok_or_else(|| JsError::new("no development environment is installed"))?;
            if environment.report.java_release != project.java_release {
                return Err(JsError::new(&format!(
                    "Minecraft {} requires Java {}, the project targets Java {}",
                    environment.report.minecraft, environment.report.java_release, project.java_release
                )));
            }
            class_path.extend(environment.class_path.iter().cloned());
            output_mapping = environment.output.clone();
        }
        let explicit = project
            .class_path
            .iter()
            .map(|id| {
                self.class_path
                    .get(id)
                    .map(|bytes| ClassPathArchive { id: id.clone(), bytes: Arc::clone(bytes) })
                    .ok_or_else(|| JsError::new(&format!("classpath archive {id} has not been provided")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        class_path.extend(explicit);
        let request = BuildRequest {
            mod_id: project.mod_id,
            release,
            sources: project.sources.into_iter().map(|s| SourceUnit { path: s.path, text: s.text }).collect(),
            resources: self.resources.iter().map(|(path, bytes)| Resource { path: path.clone(), bytes: bytes.clone() }).collect(),
            class_path,
            manifest_attributes: project.manifest,
            debug_info: project.debug_info,
            parameter_names: project.parameter_names,
            output_mapping,
        };
        let outcome = run_build(&mut self.compiler, &request, &mut JsMonitor(monitor));
        let (summary, jar) = match outcome {
            Ok(artifact) => (BuildSummary::succeeded(&artifact), Some(artifact.jar)),
            Err(failure) => (BuildSummary::failed(&failure), None),
        };
        Ok(BuildOutcome { summary: serde_json::to_string(&summary)?, jar })
    }
}
