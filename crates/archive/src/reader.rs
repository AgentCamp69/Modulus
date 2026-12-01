use std::collections::HashSet;
use std::io::Read;

use flate2::read::DeflateDecoder;

use crate::format::*;
use crate::{ArchiveError, ArchivePath, CompressionMethod, ReadLimits};

const RATIO_CHECK_THRESHOLD: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: ArchivePath,
    pub method: CompressionMethod,
    pub crc32: u32,
    pub compressed_size: u64,
    pub size: u64,
    data_start: usize,
}

#[derive(Debug)]
pub struct ArchiveReader<'a> {
    bytes: &'a [u8],
    entries: Vec<Entry>,
    limits: ReadLimits,
}

struct CentralRecord {
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: u32,
    size: u32,
    name: Vec<u8>,
    local_offset: u32,
}

impl<'a> ArchiveReader<'a> {
    pub fn new(bytes: &'a [u8], limits: ReadLimits) -> Result<Self, ArchiveError> {
        let end = find_end_of_central_directory(bytes)?;
        let total_entries = usize::from(u16_at(bytes, end + 10).ok_or(ArchiveError::NotAnArchive)?);
        let directory_size = u32_at(bytes, end + 12).ok_or(ArchiveError::NotAnArchive)? as usize;
        let directory_offset = u32_at(bytes, end + 16).ok_or(ArchiveError::NotAnArchive)? as usize;
        if u16_at(bytes, end + 4) != Some(0) || u16_at(bytes, end + 6) != Some(0) {
            return Err(ArchiveError::Unsupported { feature: "multi-disk archive", path: None });
        }
        if is_zip64(bytes, end, total_entries, directory_offset) {
            return Err(ArchiveError::Unsupported { feature: "ZIP64 archive", path: None });
        }
        if total_entries > limits.max_entries {
            return Err(ArchiveError::LimitExceeded { limit: "entry count limit", path: None });
        }
        let directory_end = directory_offset
            .checked_add(directory_size)
            .filter(|&directory_end| directory_end <= end)
            .ok_or(ArchiveError::Truncated { what: "central directory" })?;

        let mut entries = Vec::with_capacity(total_entries);
        let mut seen = HashSet::with_capacity(total_entries);
        let mut declared_total: u64 = 0;
        let mut cursor = directory_offset;
        for _ in 0..total_entries {
            let (record, next) = read_central_record(bytes, cursor, directory_end)?;
            cursor = next;
            let entry = build_entry(bytes, record, &limits)?;
            if !seen.insert(entry.path.as_str().to_owned()) {
                return Err(ArchiveError::DuplicateEntry(entry.path.to_string()));
            }
            declared_total = declared_total.saturating_add(entry.size);
            if declared_total > limits.max_total_size {
                return Err(ArchiveError::LimitExceeded { limit: "total uncompressed size limit", path: None });
            }
            entries.push(entry);
        }
        Ok(Self { bytes, entries, limits })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn find(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.path.as_str() == path)
    }

    pub fn files(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| !entry.path.is_directory())
    }

    pub fn read(&self, entry: &Entry) -> Result<Vec<u8>, ArchiveError> {
        let path = entry.path.to_string();
        let compressed_end = entry
            .data_start
            .checked_add(entry.compressed_size as usize)
            .filter(|&compressed_end| compressed_end <= self.bytes.len())
            .ok_or(ArchiveError::Truncated { what: "entry data" })?;
        let compressed = &self.bytes[entry.data_start..compressed_end];
        let data = match entry.method {
            CompressionMethod::Stored => compressed.to_vec(),
            CompressionMethod::Deflated => {
                let mut output = Vec::with_capacity(entry.size.min(self.limits.max_entry_size) as usize);
                DeflateDecoder::new(compressed)
                    .take(entry.size + 1)
                    .read_to_end(&mut output)
                    .map_err(|error| ArchiveError::Corrupt { path: path.clone(), reason: error.to_string() })?;
                output
            }
        };
        if data.len() as u64 != entry.size {
            return Err(ArchiveError::SizeMismatch(path));
        }
        if crc32fast::hash(&data) != entry.crc32 {
            return Err(ArchiveError::ChecksumMismatch(path));
        }
        Ok(data)
    }
}

fn find_end_of_central_directory(bytes: &[u8]) -> Result<usize, ArchiveError> {
    if bytes.len() < END_OF_CENTRAL_DIRECTORY_LENGTH {
        return Err(ArchiveError::NotAnArchive);
    }
    let earliest = bytes.len().saturating_sub(END_OF_CENTRAL_DIRECTORY_LENGTH + usize::from(u16::MAX));
    (earliest..=bytes.len() - END_OF_CENTRAL_DIRECTORY_LENGTH)
        .rev()
        .find(|&offset| {
            u32_at(bytes, offset) == Some(END_OF_CENTRAL_DIRECTORY_SIGNATURE)
                && u16_at(bytes, offset + 20)
                    .is_some_and(|comment| offset + END_OF_CENTRAL_DIRECTORY_LENGTH + usize::from(comment) == bytes.len())
        })
        .ok_or(ArchiveError::NotAnArchive)
}

fn is_zip64(bytes: &[u8], end: usize, total_entries: usize, directory_offset: usize) -> bool {
    let has_locator = end
        .checked_sub(ZIP64_LOCATOR_LENGTH)
        .is_some_and(|locator| u32_at(bytes, locator) == Some(ZIP64_LOCATOR_SIGNATURE));
    has_locator || total_entries == usize::from(u16::MAX) || directory_offset == u32::MAX as usize
}

fn read_central_record(bytes: &[u8], offset: usize, limit: usize) -> Result<(CentralRecord, usize), ArchiveError> {
    let truncated = ArchiveError::Truncated { what: "central directory entry" };
    if offset + CENTRAL_HEADER_LENGTH > limit || u32_at(bytes, offset) != Some(CENTRAL_HEADER_SIGNATURE) {
        return Err(truncated);
    }
    let field16 = |at: usize| u16_at(bytes, offset + at).ok_or(ArchiveError::Truncated { what: "central header" });
    let field32 = |at: usize| u32_at(bytes, offset + at).ok_or(ArchiveError::Truncated { what: "central header" });
    let name_length = usize::from(field16(28)?);
    let extra_length = usize::from(field16(30)?);
    let comment_length = usize::from(field16(32)?);
    let name_start = offset + CENTRAL_HEADER_LENGTH;
    let next = name_start + name_length + extra_length + comment_length;
    if next > limit {
        return Err(truncated);
    }
    let record = CentralRecord {
        flags: field16(8)?,
        method: field16(10)?,
        crc32: field32(16)?,
        compressed_size: field32(20)?,
        size: field32(24)?,
        name: bytes[name_start..name_start + name_length].to_vec(),
        local_offset: field32(42)?,
    };
    Ok((record, next))
}

fn build_entry(bytes: &[u8], record: CentralRecord, limits: &ReadLimits) -> Result<Entry, ArchiveError> {
    let name = decode_name(&record)?;
    let path = ArchivePath::new(name)?;
    let label = || Some(path.to_string());
    if record.flags & FLAG_ENCRYPTED != 0 {
        return Err(ArchiveError::Unsupported { feature: "encrypted entry", path: label() });
    }
    let method = match record.method {
        METHOD_STORED => CompressionMethod::Stored,
        METHOD_DEFLATED => CompressionMethod::Deflated,
        _ => return Err(ArchiveError::Unsupported { feature: "compression method", path: label() }),
    };
    let size = u64::from(record.size);
    let compressed_size = u64::from(record.compressed_size);
    if record.size == u32::MAX || record.compressed_size == u32::MAX {
        return Err(ArchiveError::Unsupported { feature: "ZIP64 entry", path: label() });
    }
    if size > limits.max_entry_size {
        return Err(ArchiveError::LimitExceeded { limit: "entry size limit", path: label() });
    }
    if method == CompressionMethod::Stored && size != compressed_size {
        return Err(ArchiveError::SizeMismatch(path.to_string()));
    }
    if size > RATIO_CHECK_THRESHOLD && size / compressed_size.max(1) > limits.max_compression_ratio {
        return Err(ArchiveError::LimitExceeded { limit: "compression ratio limit", path: label() });
    }
    let data_start = check_local_header(bytes, &record, &path)?;
    Ok(Entry { path, method, crc32: record.crc32, compressed_size, size, data_start })
}

fn decode_name(record: &CentralRecord) -> Result<String, ArchiveError> {
    let lossy = || String::from_utf8_lossy(&record.name).into_owned();
    if record.flags & FLAG_UTF8 == 0 && !record.name.is_ascii() {
        return Err(ArchiveError::Unsupported { feature: "non-UTF-8 file name", path: Some(lossy()) });
    }
    String::from_utf8(record.name.clone())
        .map_err(|_| ArchiveError::Unsupported { feature: "invalid UTF-8 file name", path: Some(lossy()) })
}

fn check_local_header(bytes: &[u8], record: &CentralRecord, path: &ArchivePath) -> Result<usize, ArchiveError> {
    let offset = record.local_offset as usize;
    let mismatch = || ArchiveError::HeaderMismatch(path.to_string());
    if u32_at(bytes, offset) != Some(LOCAL_HEADER_SIGNATURE) {
        return Err(mismatch());
    }
    let flags = u16_at(bytes, offset + 6).ok_or_else(mismatch)?;
    let method = u16_at(bytes, offset + 8).ok_or_else(mismatch)?;
    let name_length = usize::from(u16_at(bytes, offset + 26).ok_or_else(mismatch)?);
    let extra_length = usize::from(u16_at(bytes, offset + 28).ok_or_else(mismatch)?);
    let name_start = offset + LOCAL_HEADER_LENGTH;
    let local_name = bytes.get(name_start..name_start + name_length).ok_or_else(mismatch)?;
    if method != record.method || local_name != record.name.as_slice() {
        return Err(mismatch());
    }
    if flags & FLAG_DATA_DESCRIPTOR == 0 {
        let crc32 = u32_at(bytes, offset + 14).ok_or_else(mismatch)?;
        let compressed_size = u32_at(bytes, offset + 18).ok_or_else(mismatch)?;
        let size = u32_at(bytes, offset + 22).ok_or_else(mismatch)?;
        if crc32 != record.crc32 || compressed_size != record.compressed_size || size != record.size {
            return Err(mismatch());
        }
    }
    Ok(name_start + name_length + extra_length)
}
