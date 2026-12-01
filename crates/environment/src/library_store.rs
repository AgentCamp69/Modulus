use std::collections::HashMap;
use std::sync::Arc;

use modulus_resolver::{Checksum, Library, MinecraftVersion};

use crate::MissingLibrary;

#[derive(Debug, Clone, Default)]
pub struct LibraryStore {
    by_sha1: HashMap<String, Arc<[u8]>>,
}

pub fn sha1_hex(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes).digest().to_string()
}

impl LibraryStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn wanted(version: &MinecraftVersion) -> HashMap<String, &Library> {
        version.libraries.iter().filter_map(|library| match &library.download.checksum {
            Checksum::Sha1(sha1) => Some((sha1.clone(), library)),
            Checksum::Sha256(_) => None,
        }).collect()
    }

    pub fn offer(&mut self, bytes: Vec<u8>, wanted: &HashMap<String, &Library>) -> Option<String> {
        let sha1 = sha1_hex(&bytes);
        if !wanted.contains_key(&sha1) {
            return None;
        }
        self.by_sha1.entry(sha1.clone()).or_insert_with(|| Arc::from(bytes));
        Some(sha1)
    }

    pub fn get(&self, library: &Library) -> Option<&Arc<[u8]>> {
        match &library.download.checksum {
            Checksum::Sha1(sha1) => self.by_sha1.get(sha1),
            Checksum::Sha256(_) => None,
        }
    }

    pub fn missing(&self, version: &MinecraftVersion) -> Vec<MissingLibrary> {
        version
            .libraries
            .iter()
            .filter(|library| self.get(library).is_none())
            .map(|library| MissingLibrary {
                coordinate: library.coordinate.to_string(),
                path: library.path.clone(),
                sha1: match &library.download.checksum {
                    Checksum::Sha1(sha1) | Checksum::Sha256(sha1) => sha1.clone(),
                },
                size: library.download.size,
            })
            .collect()
    }

}
