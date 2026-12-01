use modulus_build_validator::{Finding, Severity as FindingSeverity};
use modulus_core::{BuildArtifact, BuildFailure};
use modulus_java_toolchain::{Diagnostic, Severity};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildSummary {
    pub status: &'static str,
    pub stage: Option<&'static str>,
    pub message: Option<String>,
    pub diagnostics: Vec<DiagnosticSummary>,
    pub findings: Vec<FindingSummary>,
    pub classes: Vec<String>,
    pub jar_size: Option<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticSummary {
    severity: &'static str,
    code: Option<String>,
    message: String,
    file: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    start: Option<u32>,
    end: Option<u32>,
}

#[derive(Serialize)]
pub struct FindingSummary {
    severity: &'static str,
    location: String,
    message: String,
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Note => "note",
    }
}

fn diagnostics(diagnostics: &[Diagnostic]) -> Vec<DiagnosticSummary> {
    diagnostics
        .iter()
        .map(|diagnostic| DiagnosticSummary {
            severity: severity_label(diagnostic.severity),
            code: diagnostic.code.clone(),
            message: diagnostic.message.clone(),
            file: diagnostic.file.clone(),
            line: diagnostic.span.map(|span| span.line),
            column: diagnostic.span.map(|span| span.column),
            start: diagnostic.span.map(|span| span.start),
            end: diagnostic.span.map(|span| span.end),
        })
        .collect()
}

fn findings(findings: &[Finding]) -> Vec<FindingSummary> {
    findings
        .iter()
        .map(|finding| FindingSummary {
            severity: if finding.severity == FindingSeverity::Error { "error" } else { "warning" },
            location: finding.location.clone(),
            message: finding.message.clone(),
        })
        .collect()
}

impl BuildSummary {
    pub fn succeeded(artifact: &BuildArtifact) -> Self {
        Self {
            status: "succeeded",
            stage: None,
            message: None,
            diagnostics: diagnostics(&artifact.diagnostics),
            findings: findings(&artifact.validation.findings),
            classes: artifact.classes.clone(),
            jar_size: Some(artifact.jar.len()),
        }
    }

    pub fn failed(failure: &BuildFailure) -> Self {
        let (status, diagnostic_list, finding_list, problems): (_, &[Diagnostic], &[_], Vec<FindingSummary>) = match failure {
            BuildFailure::Cancelled { .. } => ("cancelled", &[], &[], Vec::new()),
            BuildFailure::CompilationErrors { diagnostics } => ("failed", diagnostics, &[], Vec::new()),
            BuildFailure::InvalidBytecode { problems, diagnostics } => (
                "failed",
                diagnostics,
                &[],
                problems
                    .iter()
                    .map(|problem| FindingSummary { severity: "error", location: "bytecode".into(), message: problem.to_string() })
                    .collect(),
            ),
            BuildFailure::ValidationFailed { findings, diagnostics } => ("failed", diagnostics, findings, Vec::new()),
            _ => ("failed", &[], &[], Vec::new()),
        };
        let mut finding_summaries = findings(finding_list);
        finding_summaries.extend(problems);
        Self {
            status,
            stage: Some(failure.stage().id()),
            message: Some(failure.to_string()),
            diagnostics: diagnostics(diagnostic_list),
            findings: finding_summaries,
            classes: Vec::new(),
            jar_size: None,
        }
    }
}
