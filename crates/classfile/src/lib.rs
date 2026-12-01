mod constant_pool;
mod error;
mod mutf8;
mod raw;
mod reader;

pub use constant_pool::{Constant, ConstantPool};
pub use error::ClassFileError;
pub use mutf8::encode as encode_modified_utf8;
pub use raw::{RawAttribute, RawClass, RawMember};

use reader::Reader;

const MAGIC: u32 = 0xCAFE_BABE;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ClassVersion {
    pub major: u16,
    pub minor: u16,
}

impl ClassVersion {
    pub const fn for_release(release: u16) -> Self {
        Self { major: release + 44, minor: 0 }
    }

    pub fn java_release(self) -> Option<u16> {
        (self.major >= 45).then(|| if self.major <= 48 { 1 } else { self.major - 44 })
    }

    pub fn uses_preview_features(self) -> bool {
        self.major >= 56 && self.minor == 0xFFFF
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessFlags(pub u16);

impl AccessFlags {
    pub const PUBLIC: u16 = 0x0001;
    pub const PRIVATE: u16 = 0x0002;
    pub const PROTECTED: u16 = 0x0004;
    pub const STATIC: u16 = 0x0008;
    pub const FINAL: u16 = 0x0010;
    pub const INTERFACE: u16 = 0x0200;
    pub const ABSTRACT: u16 = 0x0400;
    pub const SYNTHETIC: u16 = 0x1000;
    pub const ANNOTATION: u16 = 0x2000;
    pub const ENUM: u16 = 0x4000;
    pub const MODULE: u16 = 0x8000;

    pub fn contains(self, flag: u16) -> bool {
        self.0 & flag == flag
    }
}

#[derive(Debug, Clone)]
pub struct Attribute {
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub access: AccessFlags,
    pub name: String,
    pub descriptor: String,
    pub attributes: Vec<Attribute>,
}

#[derive(Debug, Clone)]
pub struct ClassFile {
    pub version: ClassVersion,
    pub constant_pool: ConstantPool,
    pub access: AccessFlags,
    pub name: String,
    pub super_name: Option<String>,
    pub interfaces: Vec<String>,
    pub fields: Vec<Member>,
    pub methods: Vec<Member>,
    pub attributes: Vec<Attribute>,
}

impl ClassFile {
    pub fn parse(bytes: &[u8]) -> Result<Self, ClassFileError> {
        let mut reader = Reader::new(bytes);
        let magic = reader.u32()?;
        if magic != MAGIC {
            return Err(ClassFileError::BadMagic(magic));
        }
        let minor = reader.u16()?;
        let major = reader.u16()?;
        let constant_pool = ConstantPool::read(&mut reader)?;
        let access = AccessFlags(reader.u16()?);
        let name = constant_pool.class_name(reader.u16()?)?.to_owned();
        let super_index = reader.u16()?;
        let super_name = match super_index {
            0 => None,
            index => Some(constant_pool.class_name(index)?.to_owned()),
        };
        let interface_count = reader.u16()?;
        let interfaces = (0..interface_count)
            .map(|_| Ok(constant_pool.class_name(reader.u16()?)?.to_owned()))
            .collect::<Result<Vec<_>, ClassFileError>>()?;
        let fields = read_members(&mut reader, &constant_pool)?;
        let methods = read_members(&mut reader, &constant_pool)?;
        let attributes = read_attributes(&mut reader, &constant_pool)?;
        if !reader.is_empty() {
            return Err(ClassFileError::TrailingBytes { offset: reader.position() });
        }
        Ok(Self {
            version: ClassVersion { major, minor },
            constant_pool,
            access,
            name,
            super_name,
            interfaces,
            fields,
            methods,
            attributes,
        })
    }

    pub fn attribute(&self, name: &str) -> Option<&Attribute> {
        self.attributes.iter().find(|attribute| attribute.name == name)
    }

    pub fn annotation_types(&self) -> Vec<&str> {
        ["RuntimeVisibleAnnotations", "RuntimeInvisibleAnnotations"]
            .into_iter()
            .filter_map(|name| self.attribute(name))
            .flat_map(|attribute| top_level_annotation_types(&attribute.data, &self.constant_pool))
            .collect()
    }
}

fn read_members(reader: &mut Reader<'_>, pool: &ConstantPool) -> Result<Vec<Member>, ClassFileError> {
    let count = reader.u16()?;
    (0..count)
        .map(|_| {
            Ok(Member {
                access: AccessFlags(reader.u16()?),
                name: pool.utf8(reader.u16()?)?.to_owned(),
                descriptor: pool.utf8(reader.u16()?)?.to_owned(),
                attributes: read_attributes(reader, pool)?,
            })
        })
        .collect()
}

fn read_attributes(reader: &mut Reader<'_>, pool: &ConstantPool) -> Result<Vec<Attribute>, ClassFileError> {
    let count = reader.u16()?;
    (0..count)
        .map(|_| {
            let name = pool.utf8(reader.u16()?)?.to_owned();
            let length = reader.u32()? as usize;
            let data = reader.take(length)?.to_vec();
            Ok(Attribute { name, data })
        })
        .collect()
}

fn top_level_annotation_types<'a>(data: &[u8], pool: &'a ConstantPool) -> Vec<&'a str> {
    let mut reader = Reader::new(data);
    let mut types = Vec::new();
    let Ok(count) = reader.u16() else {
        return types;
    };
    for _ in 0..count {
        let Ok(type_index) = reader.u16() else {
            break;
        };
        if let Ok(descriptor) = pool.utf8(type_index) {
            types.push(descriptor);
        }
        if skip_element_pairs(&mut reader).is_err() {
            break;
        }
    }
    types
}

fn skip_element_pairs(reader: &mut Reader<'_>) -> Result<(), ClassFileError> {
    let pairs = reader.u16()?;
    for _ in 0..pairs {
        reader.u16()?;
        skip_element_value(reader)?;
    }
    Ok(())
}

fn skip_element_value(reader: &mut Reader<'_>) -> Result<(), ClassFileError> {
    match reader.u8()? {
        b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b's' | b'c' => {
            reader.u16()?;
        }
        b'e' => {
            reader.u16()?;
            reader.u16()?;
        }
        b'@' => {
            reader.u16()?;
            skip_element_pairs(reader)?;
        }
        b'[' => {
            let values = reader.u16()?;
            for _ in 0..values {
                skip_element_value(reader)?;
            }
        }
        tag => return Err(ClassFileError::UnknownElementValueTag(tag)),
    }
    Ok(())
}
