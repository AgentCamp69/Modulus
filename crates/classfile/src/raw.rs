use crate::constant_pool::{Constant, ConstantPool};
use crate::reader::Reader;
use crate::{ClassFileError, mutf8};

#[derive(Debug, Clone, PartialEq)]
pub struct RawAttribute {
    pub name: u16,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawMember {
    pub access: u16,
    pub name: u16,
    pub descriptor: u16,
    pub attributes: Vec<RawAttribute>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawClass {
    pub minor: u16,
    pub major: u16,
    pub constant_pool: ConstantPool,
    pub access: u16,
    pub this_class: u16,
    pub super_class: u16,
    pub interfaces: Vec<u16>,
    pub fields: Vec<RawMember>,
    pub methods: Vec<RawMember>,
    pub attributes: Vec<RawAttribute>,
}

impl RawClass {
    pub fn parse(bytes: &[u8]) -> Result<Self, ClassFileError> {
        let mut reader = Reader::new(bytes);
        let magic = reader.u32()?;
        if magic != 0xCAFE_BABE {
            return Err(ClassFileError::BadMagic(magic));
        }
        let minor = reader.u16()?;
        let major = reader.u16()?;
        let constant_pool = ConstantPool::read(&mut reader)?;
        let access = reader.u16()?;
        let this_class = reader.u16()?;
        let super_class = reader.u16()?;
        let interface_count = reader.u16()?;
        let interfaces = (0..interface_count).map(|_| reader.u16()).collect::<Result<Vec<_>, _>>()?;
        let fields = read_members(&mut reader)?;
        let methods = read_members(&mut reader)?;
        let attributes = read_attributes(&mut reader)?;
        if !reader.is_empty() {
            return Err(ClassFileError::TrailingBytes { offset: reader.position() });
        }
        Ok(Self { minor, major, constant_pool, access, this_class, super_class, interfaces, fields, methods, attributes })
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, ClassFileError> {
        let mut output = Vec::with_capacity(4096);
        put_u32(&mut output, 0xCAFE_BABE);
        put_u16(&mut output, self.minor);
        put_u16(&mut output, self.major);
        self.constant_pool.write(&mut output)?;
        put_u16(&mut output, self.access);
        put_u16(&mut output, self.this_class);
        put_u16(&mut output, self.super_class);
        put_count(&mut output, self.interfaces.len())?;
        for interface in &self.interfaces {
            put_u16(&mut output, *interface);
        }
        for members in [&self.fields, &self.methods] {
            put_count(&mut output, members.len())?;
            for member in members {
                put_u16(&mut output, member.access);
                put_u16(&mut output, member.name);
                put_u16(&mut output, member.descriptor);
                write_attributes(&mut output, &member.attributes)?;
            }
        }
        write_attributes(&mut output, &self.attributes)?;
        Ok(output)
    }

    pub fn attribute_name(&self, attribute: &RawAttribute) -> Option<&str> {
        self.constant_pool.utf8(attribute.name).ok()
    }
}

fn read_members(reader: &mut Reader<'_>) -> Result<Vec<RawMember>, ClassFileError> {
    let count = reader.u16()?;
    (0..count)
        .map(|_| {
            Ok(RawMember {
                access: reader.u16()?,
                name: reader.u16()?,
                descriptor: reader.u16()?,
                attributes: read_attributes(reader)?,
            })
        })
        .collect()
}

pub(crate) fn read_attributes(reader: &mut Reader<'_>) -> Result<Vec<RawAttribute>, ClassFileError> {
    let count = reader.u16()?;
    (0..count)
        .map(|_| {
            let name = reader.u16()?;
            let length = reader.u32()? as usize;
            Ok(RawAttribute { name, data: reader.take(length)?.to_vec() })
        })
        .collect()
}

pub(crate) fn write_attributes(output: &mut Vec<u8>, attributes: &[RawAttribute]) -> Result<(), ClassFileError> {
    put_count(output, attributes.len())?;
    for attribute in attributes {
        put_u16(output, attribute.name);
        let length = u32::try_from(attribute.data.len()).map_err(|_| ClassFileError::TooLarge("attribute"))?;
        put_u32(output, length);
        output.extend_from_slice(&attribute.data);
    }
    Ok(())
}

pub(crate) fn put_u16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_be_bytes());
}

pub(crate) fn put_u32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_be_bytes());
}

fn put_count(output: &mut Vec<u8>, count: usize) -> Result<(), ClassFileError> {
    put_u16(output, u16::try_from(count).map_err(|_| ClassFileError::TooLarge("table"))?);
    Ok(())
}

impl ConstantPool {
    pub(crate) fn write(&self, output: &mut Vec<u8>) -> Result<(), ClassFileError> {
        let count = u16::try_from(self.len()).map_err(|_| ClassFileError::TooLarge("constant pool"))?;
        put_u16(output, count);
        for (_, constant) in self.entries() {
            match constant {
                Constant::Utf8(text) => write_utf8(output, &mutf8::encode(text))?,
                Constant::RawUtf8(bytes) => write_utf8(output, bytes)?,
                Constant::Integer(value) => {
                    output.push(3);
                    put_u32(output, *value as u32);
                }
                Constant::Float(value) => {
                    output.push(4);
                    put_u32(output, value.to_bits());
                }
                Constant::Long(value) => {
                    output.push(5);
                    output.extend_from_slice(&value.to_be_bytes());
                }
                Constant::Double(value) => {
                    output.push(6);
                    output.extend_from_slice(&value.to_bits().to_be_bytes());
                }
                Constant::Class { name } => tagged(output, 7, &[*name]),
                Constant::String { value } => tagged(output, 8, &[*value]),
                Constant::FieldRef { class, name_and_type } => tagged(output, 9, &[*class, *name_and_type]),
                Constant::MethodRef { class, name_and_type } => tagged(output, 10, &[*class, *name_and_type]),
                Constant::InterfaceMethodRef { class, name_and_type } => tagged(output, 11, &[*class, *name_and_type]),
                Constant::NameAndType { name, descriptor } => tagged(output, 12, &[*name, *descriptor]),
                Constant::MethodHandle { kind, reference } => {
                    output.push(15);
                    output.push(*kind);
                    put_u16(output, *reference);
                }
                Constant::MethodType { descriptor } => tagged(output, 16, &[*descriptor]),
                Constant::Dynamic { bootstrap_method, name_and_type } => tagged(output, 17, &[*bootstrap_method, *name_and_type]),
                Constant::InvokeDynamic { bootstrap_method, name_and_type } => {
                    tagged(output, 18, &[*bootstrap_method, *name_and_type]);
                }
                Constant::Module { name } => tagged(output, 19, &[*name]),
                Constant::Package { name } => tagged(output, 20, &[*name]),
                Constant::Unusable => {}
            }
        }
        Ok(())
    }
}

fn write_utf8(output: &mut Vec<u8>, bytes: &[u8]) -> Result<(), ClassFileError> {
    output.push(1);
    put_u16(output, u16::try_from(bytes.len()).map_err(|_| ClassFileError::TooLarge("string constant"))?);
    output.extend_from_slice(bytes);
    Ok(())
}

fn tagged(output: &mut Vec<u8>, tag: u8, values: &[u16]) {
    output.push(tag);
    for value in values {
        put_u16(output, *value);
    }
}
