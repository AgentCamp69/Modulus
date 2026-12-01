mod issue;
mod metadata;
mod references;
mod version_range;

pub use issue::{IssueSeverity, MetadataIssue};
pub use metadata::{
    Dependency, DependencyKind, Entrypoint, Environment, MixinConfigReference, ModMetadata, ParseOutcome,
    SCHEMA_VERSION, is_valid_mod_id, parse,
};
pub use references::{ModContents, check_references};
