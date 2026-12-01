use crate::ClassFileError;
use crate::mutf8;
use crate::reader::Reader;

#[derive(Debug, Clone, PartialEq)]
pub enum Constant {
    Utf8(String),
    RawUtf8(Vec<u8>),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class { name: u16 },
    String { value: u16 },
    FieldRef { class: u16, name_and_type: u16 },
    MethodRef { class: u16, name_and_type: u16 },
    InterfaceMethodRef { class: u16, name_and_type: u16 },
    NameAndType { name: u16, descriptor: u16 },
    MethodHandle { kind: u8, reference: u16 },
    MethodType { descriptor: u16 },
    Dynamic { bootstrap_method: u16, name_and_type: u16 },
    InvokeDynamic { bootstrap_method: u16, name_and_type: u16 },
    Module { name: u16 },
    Package { name: u16 },
    Unusable,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConstantPool {
    entries: Vec<Constant>,
}

impl ConstantPool {
    pub(crate) fn read(reader: &mut Reader<'_>) -> Result<Self, ClassFileError> {
        let count = reader.u16()?;
        let mut entries = Vec::with_capacity(usize::from(count));
        entries.push(Constant::Unusable);
        while entries.len() < usize::from(count) {
            let offset = reader.position();
            let constant = match reader.u8()? {
                1 => {
                    let length = reader.u16()?;
                    let bytes = reader.take(usize::from(length))?;
                    match mutf8::decode(bytes)? {
                        mutf8::Decoded::Text(text) => Constant::Utf8(text),
                        mutf8::Decoded::UnpairedSurrogate => Constant::RawUtf8(bytes.to_vec()),
                    }
                }
                3 => Constant::Integer(reader.u32()? as i32),
                4 => Constant::Float(f32::from_bits(reader.u32()?)),
                5 => Constant::Long(reader.u64()? as i64),
                6 => Constant::Double(f64::from_bits(reader.u64()?)),
                7 => Constant::Class { name: reader.u16()? },
                8 => Constant::String { value: reader.u16()? },
                9 => Constant::FieldRef { class: reader.u16()?, name_and_type: reader.u16()? },
                10 => Constant::MethodRef { class: reader.u16()?, name_and_type: reader.u16()? },
                11 => Constant::InterfaceMethodRef { class: reader.u16()?, name_and_type: reader.u16()? },
                12 => Constant::NameAndType { name: reader.u16()?, descriptor: reader.u16()? },
                15 => Constant::MethodHandle { kind: reader.u8()?, reference: reader.u16()? },
                16 => Constant::MethodType { descriptor: reader.u16()? },
                17 => Constant::Dynamic { bootstrap_method: reader.u16()?, name_and_type: reader.u16()? },
                18 => Constant::InvokeDynamic { bootstrap_method: reader.u16()?, name_and_type: reader.u16()? },
                19 => Constant::Module { name: reader.u16()? },
                20 => Constant::Package { name: reader.u16()? },
                tag => return Err(ClassFileError::UnknownConstantTag { tag, offset }),
            };
            let wide = matches!(constant, Constant::Long(_) | Constant::Double(_));
            entries.push(constant);
            if wide {
                entries.push(Constant::Unusable);
            }
        }
        if entries.len() != usize::from(count) {
            return Err(ClassFileError::MalformedConstantPool);
        }
        Ok(Self { entries })
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.len() <= 1
    }

    pub fn get(&self, index: u16) -> Result<&Constant, ClassFileError> {
        match self.entries.get(usize::from(index)) {
            Some(Constant::Unusable) | None => Err(ClassFileError::BadConstantIndex { index }),
            Some(constant) => Ok(constant),
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (u16, &Constant)> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, constant)| !matches!(constant, Constant::Unusable))
            .map(|(index, constant)| (index as u16, constant))
    }

    pub fn set(&mut self, index: u16, constant: Constant) -> Result<(), ClassFileError> {
        let wide = matches!(constant, Constant::Long(_) | Constant::Double(_));
        match self.entries.get_mut(usize::from(index)) {
            Some(slot) if !matches!(slot, Constant::Unusable) && !wide && !matches!(slot, Constant::Long(_) | Constant::Double(_)) => {
                *slot = constant;
                Ok(())
            }
            _ => Err(ClassFileError::BadConstantIndex { index }),
        }
    }

    pub fn push(&mut self, constant: Constant) -> Result<u16, ClassFileError> {
        let wide = matches!(constant, Constant::Long(_) | Constant::Double(_));
        let index = u16::try_from(self.entries.len()).map_err(|_| ClassFileError::TooLarge("constant pool"))?;
        let needed = if wide { 2 } else { 1 };
        if self.entries.len() + needed > usize::from(u16::MAX) {
            return Err(ClassFileError::TooLarge("constant pool"));
        }
        self.entries.push(constant);
        if wide {
            self.entries.push(Constant::Unusable);
        }
        Ok(index)
    }

    pub fn utf8(&self, index: u16) -> Result<&str, ClassFileError> {
        match self.get(index)? {
            Constant::Utf8(value) => Ok(value),
            _ => Err(ClassFileError::UnexpectedConstant { index, expected: "Utf8" }),
        }
    }

    pub fn class_name(&self, index: u16) -> Result<&str, ClassFileError> {
        match self.get(index)? {
            Constant::Class { name } => self.utf8(*name),
            _ => Err(ClassFileError::UnexpectedConstant { index, expected: "Class" }),
        }
    }

    pub fn referenced_classes(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|constant| match constant {
            Constant::Class { name } => self.utf8(*name).ok(),
            _ => None,
        })
    }
}
