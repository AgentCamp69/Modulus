use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClassFileError {
    UnexpectedEnd { offset: usize },
    BadMagic(u32),
    UnknownConstantTag { tag: u8, offset: usize },
    MalformedConstantPool,
    BadConstantIndex { index: u16 },
    UnexpectedConstant { index: u16, expected: &'static str },
    InvalidModifiedUtf8,
    UnknownElementValueTag(u8),
    TrailingBytes { offset: usize },
    TooLarge(&'static str),
}

impl fmt::Display for ClassFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEnd { offset } => write!(f, "class file ends unexpectedly at byte {offset}"),
            Self::BadMagic(magic) => write!(f, "not a class file (magic {magic:#010x})"),
            Self::UnknownConstantTag { tag, offset } => {
                write!(f, "unknown constant pool tag {tag} at byte {offset}")
            }
            Self::MalformedConstantPool => f.write_str("constant pool entry count does not match"),
            Self::BadConstantIndex { index } => write!(f, "invalid constant pool index {index}"),
            Self::UnexpectedConstant { index, expected } => {
                write!(f, "constant pool entry {index} is not {expected}")
            }
            Self::InvalidModifiedUtf8 => f.write_str("invalid modified UTF-8 string"),
            Self::UnknownElementValueTag(tag) => write!(f, "unknown annotation element tag {tag:#04x}"),
            Self::TrailingBytes { offset } => write!(f, "unexpected data after class end at byte {offset}"),
            Self::TooLarge(what) => write!(f, "{what} exceeds the class file format limit"),
        }
    }
}

impl std::error::Error for ClassFileError {}
