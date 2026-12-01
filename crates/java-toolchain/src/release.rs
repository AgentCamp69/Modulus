use std::fmt;

use modulus_classfile::ClassVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum JavaRelease {
    Java21,
    Java25,
}

impl JavaRelease {
    pub const ALL: [JavaRelease; 2] = [JavaRelease::Java21, JavaRelease::Java25];

    pub fn from_number(number: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|release| release.number() == number)
    }

    pub fn number(self) -> u16 {
        match self {
            Self::Java21 => 21,
            Self::Java25 => 25,
        }
    }

    pub fn class_version(self) -> ClassVersion {
        ClassVersion::for_release(self.number())
    }
}

impl fmt::Display for JavaRelease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Java {}", self.number())
    }
}
