use std::collections::HashSet;
use std::io::Write;

use flate2::Compression as DeflateLevel;
use flate2::write::DeflateEncoder;

use crate::format::*;
use crate::{ArchiveError, ArchivePath, CompressionMethod};

const VERSION_STORED: u16 = 10;
const VERSION_DEFLATED: u16 = 20;
const DIRECTORY_ATTRIBUTE: u32 = 0x10;

struct CentralEntry {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: u32,
    size: u32,
    local_offset: u32,
    external_attributes: u32,
}

#[derive(Default)]
pub struct ArchiveWriter {
    output: Vec<u8>,
    central: Vec<CentralEntry>,
    names: HashSet<String>,
}

impl ArchiveWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, path: &str) -> bool {
        self.names.contains(path)
    }

    pub fn add_directory(&mut self, path: &ArchivePath) -> Result<(), ArchiveError> {
        if !path.is_directory() {
            return Err(ArchiveError::UnsafePath { path: path.to_string(), reason: "directory must end with /" });
        }
        self.push(path, &[], 0, CompressionMethod::Stored, DIRECTORY_ATTRIBUTE)
    }

    pub fn add_file(&mut self, path: &ArchivePath, data: &[u8], method: CompressionMethod) -> Result<(), ArchiveError> {
        if path.is_directory() {
            return Err(ArchiveError::UnsafePath { path: path.to_string(), reason: "file path ends with /" });
        }
        let crc32 = crc32fast::hash(data);
        if method == CompressionMethod::Deflated && !data.is_empty() {
            let mut encoder = DeflateEncoder::new(Vec::new(), DeflateLevel::best());
            let compressed = encoder
                .write_all(data)
                .and_then(|()| encoder.finish())
                .map_err(|error| ArchiveError::Corrupt { path: path.to_string(), reason: error.to_string() })?;
            if compressed.len() < data.len() {
                return self.push_compressed(path, &compressed, data.len(), crc32);
            }
        }
        self.push(path, data, crc32, CompressionMethod::Stored, 0)
    }

    pub fn finish(mut self) -> Result<Vec<u8>, ArchiveError> {
        let entry_count = u16::try_from(self.central.len())
            .ok()
            .filter(|&count| count < u16::MAX)
            .ok_or(ArchiveError::LimitExceeded { limit: "65,534 entries without ZIP64", path: None })?;
        let directory_offset = self.offset()?;
        let central = std::mem::take(&mut self.central);
        for entry in &central {
            self.write_central(entry);
        }
        let directory_size = self.offset()? - directory_offset;
        let output = &mut self.output;
        put_u32(output, END_OF_CENTRAL_DIRECTORY_SIGNATURE);
        put_u16(output, 0);
        put_u16(output, 0);
        put_u16(output, entry_count);
        put_u16(output, entry_count);
        put_u32(output, directory_size);
        put_u32(output, directory_offset);
        put_u16(output, 0);
        Ok(self.output)
    }

    fn push_compressed(&mut self, path: &ArchivePath, compressed: &[u8], size: usize, crc32: u32) -> Result<(), ArchiveError> {
        let size = u32::try_from(size)
            .map_err(|_| ArchiveError::LimitExceeded { limit: "4 GiB entry size", path: Some(path.to_string()) })?;
        self.write_entry(path, compressed, size, crc32, CompressionMethod::Deflated, 0)
    }

    fn push(&mut self, path: &ArchivePath, data: &[u8], crc32: u32, method: CompressionMethod, attributes: u32) -> Result<(), ArchiveError> {
        let size = u32::try_from(data.len())
            .map_err(|_| ArchiveError::LimitExceeded { limit: "4 GiB entry size", path: Some(path.to_string()) })?;
        self.write_entry(path, data, size, crc32, method, attributes)
    }

    fn write_entry(
        &mut self,
        path: &ArchivePath,
        payload: &[u8],
        size: u32,
        crc32: u32,
        method: CompressionMethod,
        external_attributes: u32,
    ) -> Result<(), ArchiveError> {
        if !self.names.insert(path.as_str().to_owned()) {
            return Err(ArchiveError::DuplicateEntry(path.to_string()));
        }
        let local_offset = self.offset()?;
        let compressed_size = u32::try_from(payload.len())
            .map_err(|_| ArchiveError::LimitExceeded { limit: "4 GiB entry size", path: Some(path.to_string()) })?;
        let name = path.as_str().as_bytes().to_vec();
        let flags = if name.is_ascii() { 0 } else { FLAG_UTF8 };
        let method = match method {
            CompressionMethod::Stored => METHOD_STORED,
            CompressionMethod::Deflated => METHOD_DEFLATED,
        };
        let output = &mut self.output;
        put_u32(output, LOCAL_HEADER_SIGNATURE);
        put_u16(output, version_needed(method));
        put_u16(output, flags);
        put_u16(output, method);
        put_u16(output, DOS_EPOCH_TIME);
        put_u16(output, DOS_EPOCH_DATE);
        put_u32(output, crc32);
        put_u32(output, compressed_size);
        put_u32(output, size);
        put_u16(output, name.len() as u16);
        put_u16(output, 0);
        output.extend_from_slice(&name);
        output.extend_from_slice(payload);
        self.central.push(CentralEntry {
            name,
            flags,
            method,
            crc32,
            compressed_size,
            size,
            local_offset,
            external_attributes,
        });
        self.offset().map(|_| ())
    }

    fn write_central(&mut self, entry: &CentralEntry) {
        let output = &mut self.output;
        put_u32(output, CENTRAL_HEADER_SIGNATURE);
        put_u16(output, VERSION_DEFLATED);
        put_u16(output, version_needed(entry.method));
        put_u16(output, entry.flags);
        put_u16(output, entry.method);
        put_u16(output, DOS_EPOCH_TIME);
        put_u16(output, DOS_EPOCH_DATE);
        put_u32(output, entry.crc32);
        put_u32(output, entry.compressed_size);
        put_u32(output, entry.size);
        put_u16(output, entry.name.len() as u16);
        put_u16(output, 0);
        put_u16(output, 0);
        put_u16(output, 0);
        put_u16(output, 0);
        put_u32(output, entry.external_attributes);
        put_u32(output, entry.local_offset);
        output.extend_from_slice(&entry.name);
    }

    fn offset(&self) -> Result<u32, ArchiveError> {
        u32::try_from(self.output.len())
            .map_err(|_| ArchiveError::LimitExceeded { limit: "4 GiB archive size without ZIP64", path: None })
    }
}

fn version_needed(method: u16) -> u16 {
    if method == METHOD_DEFLATED { VERSION_DEFLATED } else { VERSION_STORED }
}

fn put_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}
