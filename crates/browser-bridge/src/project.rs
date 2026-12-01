use modulus_project::{ProjectConfig, ProjectFiles, analyze, create_template, export_archive, import_archive, validate_project_path};
use serde::Serialize;
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LayoutSummary {
    config: ProjectConfig,
    sources: Vec<String>,
    resources: Vec<String>,
    ignored: Vec<String>,
}

#[wasm_bindgen]
#[derive(Default)]
pub struct ProjectBundle {
    files: ProjectFiles,
}

fn error(error: impl ToString) -> JsError {
    JsError::new(&error.to_string())
}

#[wasm_bindgen]
impl ProjectBundle {
    #[wasm_bindgen(constructor)]
    pub fn new() -> ProjectBundle {
        ProjectBundle::default()
    }

    #[wasm_bindgen(js_name = fromTemplate)]
    pub fn from_template(config_json: &str) -> Result<ProjectBundle, JsError> {
        let config: ProjectConfig = serde_json::from_str(config_json)?;
        Ok(ProjectBundle { files: create_template(&config).map_err(error)? })
    }

    #[wasm_bindgen(js_name = fromArchive)]
    pub fn from_archive(bytes: &[u8]) -> Result<ProjectBundle, JsError> {
        Ok(ProjectBundle { files: import_archive(bytes).map_err(error)? })
    }

    pub fn put(&mut self, path: &str, bytes: Vec<u8>) -> Result<(), JsError> {
        validate_project_path(path).map_err(error)?;
        self.files.insert(path.to_owned(), bytes);
        Ok(())
    }

    pub fn paths(&self) -> Vec<String> {
        self.files.keys().cloned().collect()
    }

    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }

    pub fn retarget(&mut self, target_json: &str) -> Result<(), JsError> {
        let target: modulus_project::Target = serde_json::from_str(target_json)?;
        modulus_project::retarget(&mut self.files, &target).map_err(error)?;
        Ok(())
    }

    #[wasm_bindgen(js_name = toArchive)]
    pub fn to_archive(&self) -> Result<Vec<u8>, JsError> {
        export_archive(&self.files).map_err(error)
    }

    pub fn analyze(&self) -> Result<String, JsError> {
        let layout = analyze(&self.files).map_err(error)?;
        let summary = LayoutSummary {
            sources: layout.sources.iter().map(|source| source.project_path.clone()).collect(),
            resources: layout.resources.iter().map(|resource| resource.path.clone()).collect(),
            ignored: layout.ignored,
            config: layout.config,
        };
        Ok(serde_json::to_string(&summary)?)
    }
}

impl ProjectBundle {
    pub(crate) fn files(&self) -> &ProjectFiles {
        &self.files
    }
}
