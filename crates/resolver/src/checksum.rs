use sha2::{Digest, Sha256};

use crate::ResolveError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
}

impl Checksum {
    pub fn sha1(hex: &str) -> Result<Self, ResolveError> {
        Self::checked(hex, 40).map(Self::Sha1)
    }

    pub fn sha256(hex: &str) -> Result<Self, ResolveError> {
        Self::checked(hex, 64).map(Self::Sha256)
    }

    pub fn from_checksum_file(contents: &str, length: usize) -> Result<Self, ResolveError> {
        let hex = contents.split_whitespace().next().unwrap_or_default();
        match length {
            40 => Self::sha1(hex),
            64 => Self::sha256(hex),
            _ => Err(ResolveError::InvalidChecksum(hex.to_owned())),
        }
    }

    fn checked(hex: &str, length: usize) -> Result<String, ResolveError> {
        let lower = hex.trim().to_ascii_lowercase();
        if lower.len() == length && lower.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(lower)
        } else {
            Err(ResolveError::InvalidChecksum(hex.to_owned()))
        }
    }

    pub fn verify(&self, artifact: &str, bytes: &[u8]) -> Result<(), ResolveError> {
        let (expected, actual) = match self {
            Self::Sha1(expected) => (expected, sha1_smol::Sha1::from(bytes).digest().to_string()),
            Self::Sha256(expected) => (expected, hex(&Sha256::digest(bytes))),
        };
        if *expected == actual {
            Ok(())
        } else {
            Err(ResolveError::ChecksumMismatch { artifact: artifact.to_owned(), expected: expected.clone(), actual })
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::Checksum;

    #[test]
    fn verifies_known_digests() {
        let sha1 = Checksum::sha1("a9993e364706816aba3e25717850c26c9cd0d89d").unwrap_or_else(|e| panic!("{e}"));
        assert!(sha1.verify("abc", b"abc").is_ok());
        assert!(sha1.verify("abd", b"abd").is_err());
        let sha256 = Checksum::sha256("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD").unwrap_or_else(|e| panic!("{e}"));
        assert!(sha256.verify("abc", b"abc").is_ok());
        assert!(Checksum::sha1("xyz").is_err());
        assert_eq!(Checksum::from_checksum_file("a9993e364706816aba3e25717850c26c9cd0d89d  file.jar\n", 40), Ok(sha1));
    }
}
