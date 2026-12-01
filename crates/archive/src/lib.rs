mod error;
mod format;
mod limits;
mod path;
mod reader;
mod writer;

pub use error::ArchiveError;
pub use limits::ReadLimits;
pub use path::ArchivePath;
pub use reader::{ArchiveReader, Entry};
pub use writer::ArchiveWriter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionMethod {
    Stored,
    Deflated,
}
