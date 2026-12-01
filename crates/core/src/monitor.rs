#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStage {
    Prepare,
    Compile,
    VerifyBytecode,
    Package,
    Validate,
}

impl BuildStage {
    pub const ALL: [BuildStage; 5] = [Self::Prepare, Self::Compile, Self::VerifyBytecode, Self::Package, Self::Validate];

    pub fn id(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Compile => "compile",
            Self::VerifyBytecode => "verify-bytecode",
            Self::Package => "package",
            Self::Validate => "validate",
        }
    }

    pub fn ordinal(self) -> usize {
        Self::ALL.iter().position(|stage| *stage == self).unwrap_or(0)
    }
}

pub trait BuildMonitor {
    fn stage_started(&mut self, stage: BuildStage);

    fn is_cancelled(&self) -> bool;
}

pub struct SilentMonitor;

impl BuildMonitor for SilentMonitor {
    fn stage_started(&mut self, _stage: BuildStage) {}

    fn is_cancelled(&self) -> bool {
        false
    }
}
