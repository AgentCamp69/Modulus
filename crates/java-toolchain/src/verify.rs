use std::collections::HashSet;
use std::fmt;

use modulus_classfile::ClassFile;

use crate::{CompileOutput, JavaRelease};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputProblem {
    Unparseable { path: String, reason: String },
    WrongVersion { path: String, found: u16, expected: u16 },
    PreviewFeatures { path: String },
    NameMismatch { path: String, class_name: String },
    Duplicate { path: String },
    SucceededWithErrors,
}

impl fmt::Display for OutputProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unparseable { path, reason } => write!(f, "{path} is not a valid class file: {reason}"),
            Self::WrongVersion { path, found, expected } => {
                write!(f, "{path} has class version {found}, expected {expected}")
            }
            Self::PreviewFeatures { path } => write!(f, "{path} depends on preview features"),
            Self::NameMismatch { path, class_name } => write!(f, "{path} declares class {class_name}"),
            Self::Duplicate { path } => write!(f, "{path} was produced more than once"),
            Self::SucceededWithErrors => f.write_str("backend reported success alongside error diagnostics"),
        }
    }
}

pub fn verify_output(output: &CompileOutput, release: JavaRelease) -> Vec<OutputProblem> {
    let mut problems = Vec::new();
    if output.successful && output.errors().next().is_some() {
        problems.push(OutputProblem::SucceededWithErrors);
    }
    let expected = release.class_version();
    let mut seen = HashSet::new();
    for file in &output.files {
        if !seen.insert(file.path.as_str()) {
            problems.push(OutputProblem::Duplicate { path: file.path.clone() });
        }
        let Some(stem) = file.path.strip_suffix(".class") else {
            continue;
        };
        let class = match ClassFile::parse(&file.bytes) {
            Ok(class) => class,
            Err(error) => {
                problems.push(OutputProblem::Unparseable { path: file.path.clone(), reason: error.to_string() });
                continue;
            }
        };
        if class.version.major != expected.major {
            problems.push(OutputProblem::WrongVersion {
                path: file.path.clone(),
                found: class.version.major,
                expected: expected.major,
            });
        }
        if class.version.uses_preview_features() {
            problems.push(OutputProblem::PreviewFeatures { path: file.path.clone() });
        }
        if class.name != stem {
            problems.push(OutputProblem::NameMismatch { path: file.path.clone(), class_name: class.name });
        }
    }
    problems
}
