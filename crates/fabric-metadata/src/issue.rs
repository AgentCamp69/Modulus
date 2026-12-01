use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IssueSeverity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataIssue {
    pub severity: IssueSeverity,
    pub location: String,
    pub message: String,
}

impl MetadataIssue {
    pub(crate) fn error(location: impl Into<String>, message: impl Into<String>) -> Self {
        Self { severity: IssueSeverity::Error, location: location.into(), message: message.into() }
    }

    pub(crate) fn warning(location: impl Into<String>, message: impl Into<String>) -> Self {
        Self { severity: IssueSeverity::Warning, location: location.into(), message: message.into() }
    }
}

impl fmt::Display for MetadataIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self.severity {
            IssueSeverity::Warning => "warning",
            IssueSeverity::Error => "error",
        };
        write!(f, "{}: {label}: {}", self.location, self.message)
    }
}
