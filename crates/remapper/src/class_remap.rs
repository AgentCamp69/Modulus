use std::collections::HashMap;

use modulus_classfile::{ClassFileError, Constant, RawAttribute, RawClass, RawMember};

use crate::{MemberResolver, RemapError};

const ACC_PRIVATE: u16 = 0x0002;
const ACC_STATIC: u16 = 0x0008;
const LAMBDA_METAFACTORY: &str = "java/lang/invoke/LambdaMetafactory";

pub trait StringValueHook {
    fn prepare(&mut self, class: &RawClass, original_class_names: &HashMap<u16, String>);

    fn resolves_private_members_through_hierarchy(&self) -> bool;

    fn remap(&mut self, annotation: &str, element: &str, value: &str, resolver: &mut MemberResolver<'_>) -> Option<String>;
}

pub struct RemappedClass {
    pub original_name: String,
    pub name: String,
    pub bytes: Vec<u8>,
}

struct Rewriter<'r, 'a, 'h, 'd> {
    class: RawClass,
    class_label: String,
    this_name: String,
    original_classes: HashMap<u16, String>,
    utf8_cache: HashMap<String, u16>,
    name_and_type_cache: HashMap<(u16, u16), u16>,
    resolver: &'r mut MemberResolver<'a>,
    hook: Option<&'h mut (dyn StringValueHook + 'd)>,
    annotation_stack: Vec<String>,
}

pub fn remap_class<'d>(
    bytes: &[u8],
    resolver: &mut MemberResolver<'_>,
    hook: Option<&mut (dyn StringValueHook + 'd)>,
) -> Result<RemappedClass, RemapError> {
    let class = RawClass::parse(bytes).map_err(|error| RemapError::ClassFile { class: "<unknown>".into(), error })?;
    let mut original_classes = HashMap::new();
    for (index, constant) in class.constant_pool.entries() {
        if let Constant::Class { name } = constant
            && let Ok(text) = class.constant_pool.utf8(*name)
        {
            original_classes.insert(index, text.to_owned());
        }
    }
    let this_name = original_classes.get(&class.this_class).cloned().unwrap_or_default();
    let utf8_cache = class
        .constant_pool
        .entries()
        .filter_map(|(index, constant)| match constant {
            Constant::Utf8(text) => Some((text.clone(), index)),
            _ => None,
        })
        .collect();
    let mut hook = hook;
    if let Some(hook) = hook.as_deref_mut() {
        hook.prepare(&class, &original_classes);
    }
    let mut rewriter = Rewriter {
        class,
        class_label: this_name.clone(),
        this_name: this_name.clone(),
        original_classes,
        utf8_cache,
        name_and_type_cache: HashMap::new(),
        resolver,
        hook,
        annotation_stack: Vec::new(),
    };
    rewriter.rewrite()?;
    let name = rewriter.resolver.class(&this_name);
    let bytes = rewriter.class.to_bytes().map_err(|error| rewriter.class_error(error))?;
    Ok(RemappedClass { original_name: this_name, name, bytes })
}

fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(offset)?, *data.get(offset + 1)?]))
}

fn write_u16(data: &mut [u8], offset: usize, value: u16) {
    data[offset..offset + 2].copy_from_slice(&value.to_be_bytes());
}

fn read_u32(data: &[u8], offset: usize) -> Option<usize> {
    let bytes = data.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
}

impl Rewriter<'_, '_, '_, '_> {
    fn class_error(&self, error: ClassFileError) -> RemapError {
        RemapError::ClassFile { class: self.class_label.clone(), error }
    }

    fn malformed(&self, reason: impl Into<String>) -> RemapError {
        RemapError::Malformed { class: self.class_label.clone(), reason: reason.into() }
    }

    fn text(&self, index: u16) -> Result<String, RemapError> {
        self.class.constant_pool.utf8(index).map(str::to_owned).map_err(|error| self.class_error(error))
    }

    fn utf8(&mut self, text: &str) -> Result<u16, RemapError> {
        if let Some(&index) = self.utf8_cache.get(text) {
            return Ok(index);
        }
        let index = self.class.constant_pool.push(Constant::Utf8(text.to_owned())).map_err(|error| self.class_error(error))?;
        self.utf8_cache.insert(text.to_owned(), index);
        Ok(index)
    }

    fn replaced(&mut self, index: u16, text: &str) -> Result<u16, RemapError> {
        if self.class.constant_pool.utf8(index).ok() == Some(text) {
            return Ok(index);
        }
        self.utf8(text)
    }

    fn name_and_type(&mut self, name: &str, descriptor: &str) -> Result<u16, RemapError> {
        let key = (self.utf8(name)?, self.utf8(descriptor)?);
        if let Some(&index) = self.name_and_type_cache.get(&key) {
            return Ok(index);
        }
        let index = self
            .class
            .constant_pool
            .push(Constant::NameAndType { name: key.0, descriptor: key.1 })
            .map_err(|error| self.class_error(error))?;
        self.name_and_type_cache.insert(key, index);
        Ok(index)
    }

    fn original_class(&self, index: u16) -> Result<String, RemapError> {
        self.original_classes.get(&index).cloned().ok_or_else(|| self.malformed(format!("constant {index} is not a class")))
    }

    fn name_and_type_text(&self, index: u16) -> Result<(String, String), RemapError> {
        match self.class.constant_pool.get(index).map_err(|error| self.class_error(error))? {
            Constant::NameAndType { name, descriptor } => Ok((self.text(*name)?, self.text(*descriptor)?)),
            _ => Err(self.malformed(format!("constant {index} is not a NameAndType"))),
        }
    }

    fn rewrite(&mut self) -> Result<(), RemapError> {
        let bootstrap_methods = self.bootstrap_methods()?;
        self.rewrite_constants(&bootstrap_methods)?;
        let mut fields = std::mem::take(&mut self.class.fields);
        for field in &mut fields {
            self.rewrite_member(field, true)?;
        }
        self.class.fields = fields;
        let mut methods = std::mem::take(&mut self.class.methods);
        for method in &mut methods {
            self.rewrite_member(method, false)?;
        }
        self.class.methods = methods;
        let mut attributes = std::mem::take(&mut self.class.attributes);
        self.rewrite_attributes(&mut attributes)?;
        self.class.attributes = attributes;
        Ok(())
    }

    fn bootstrap_methods(&self) -> Result<Vec<(u16, Vec<u16>)>, RemapError> {
        let Some(attribute) = self.class.attributes.iter().find(|a| self.class.attribute_name(a) == Some("BootstrapMethods")) else {
            return Ok(Vec::new());
        };
        let data = &attribute.data;
        let truncated = || self.malformed("truncated BootstrapMethods");
        let count = read_u16(data, 0).ok_or_else(truncated)?;
        let mut offset = 2;
        let mut methods = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let handle = read_u16(data, offset).ok_or_else(truncated)?;
            let argument_count = read_u16(data, offset + 2).ok_or_else(truncated)?;
            offset += 4;
            let mut arguments = Vec::with_capacity(usize::from(argument_count));
            for _ in 0..argument_count {
                arguments.push(read_u16(data, offset).ok_or_else(truncated)?);
                offset += 2;
            }
            methods.push((handle, arguments));
        }
        Ok(methods)
    }

    fn is_lambda_metafactory(&self, handle: u16) -> bool {
        let Ok(Constant::MethodHandle { reference, .. }) = self.class.constant_pool.get(handle) else { return false };
        let Ok(Constant::MethodRef { class, .. }) = self.class.constant_pool.get(*reference) else { return false };
        self.original_classes.get(class).is_some_and(|name| name == LAMBDA_METAFACTORY)
    }

    fn rewrite_constants(&mut self, bootstrap_methods: &[(u16, Vec<u16>)]) -> Result<(), RemapError> {
        let constants: Vec<(u16, Constant)> = self.class.constant_pool.entries().map(|(i, c)| (i, c.clone())).collect();
        let mut method_types = HashMap::new();
        for (index, constant) in &constants {
            if let Constant::MethodType { descriptor } = constant {
                method_types.insert(*index, self.text(*descriptor)?);
            }
        }
        for (index, constant) in constants {
            let replacement = match constant {
                Constant::Class { name } => {
                    let original = self.text(name)?;
                    let mapped = self.resolver.class(&original);
                    (mapped != original).then(|| -> Result<Constant, RemapError> { Ok(Constant::Class { name: self.utf8(&mapped)? }) })
                }
                Constant::FieldRef { class, name_and_type } => {
                    let owner = self.original_class(class)?;
                    let (name, descriptor) = self.name_and_type_text(name_and_type)?;
                    let mapped_name = self.resolver.field(&owner, &name, &descriptor).unwrap_or_else(|| name.clone());
                    let mapped_descriptor = self.resolver.descriptor(&descriptor);
                    (mapped_name != name || mapped_descriptor != descriptor).then(|| -> Result<Constant, RemapError> {
                        Ok(Constant::FieldRef { class, name_and_type: self.name_and_type(&mapped_name, &mapped_descriptor)? })
                    })
                }
                Constant::MethodRef { class, name_and_type } | Constant::InterfaceMethodRef { class, name_and_type } => {
                    let owner = self.original_class(class)?;
                    let (name, descriptor) = self.name_and_type_text(name_and_type)?;
                    let mapped_name = if owner.starts_with('[') {
                        None
                    } else {
                        self.resolver.method(&owner, &name, &descriptor)
                    }
                    .unwrap_or_else(|| name.clone());
                    let mapped_descriptor = self.resolver.descriptor(&descriptor);
                    (mapped_name != name || mapped_descriptor != descriptor).then(|| -> Result<Constant, RemapError> {
                        let name_and_type = self.name_and_type(&mapped_name, &mapped_descriptor)?;
                        Ok(match constant {
                            Constant::MethodRef { .. } => Constant::MethodRef { class, name_and_type },
                            _ => Constant::InterfaceMethodRef { class, name_and_type },
                        })
                    })
                }
                Constant::MethodType { descriptor } => {
                    let original = self.text(descriptor)?;
                    let mapped = self.resolver.descriptor(&original);
                    (mapped != original).then(|| -> Result<Constant, RemapError> { Ok(Constant::MethodType { descriptor: self.utf8(&mapped)? }) })
                }
                Constant::InvokeDynamic { bootstrap_method, name_and_type } => {
                    let (name, descriptor) = self.name_and_type_text(name_and_type)?;
                    let mapped_name = self.lambda_name(bootstrap_methods, &method_types, bootstrap_method, &name, &descriptor)?.unwrap_or_else(|| name.clone());
                    let mapped_descriptor = self.resolver.descriptor(&descriptor);
                    (mapped_name != name || mapped_descriptor != descriptor).then(|| -> Result<Constant, RemapError> {
                        Ok(Constant::InvokeDynamic { bootstrap_method, name_and_type: self.name_and_type(&mapped_name, &mapped_descriptor)? })
                    })
                }
                Constant::Dynamic { bootstrap_method, name_and_type } => {
                    let (name, descriptor) = self.name_and_type_text(name_and_type)?;
                    let mapped_descriptor = self.resolver.descriptor(&descriptor);
                    (mapped_descriptor != descriptor).then(|| -> Result<Constant, RemapError> {
                        Ok(Constant::Dynamic { bootstrap_method, name_and_type: self.name_and_type(&name, &mapped_descriptor)? })
                    })
                }
                _ => None,
            };
            if let Some(replacement) = replacement {
                let replacement = replacement?;
                self.class.constant_pool.set(index, replacement).map_err(|error| self.class_error(error))?;
            }
        }
        Ok(())
    }

    fn lambda_name(
        &mut self,
        bootstrap_methods: &[(u16, Vec<u16>)],
        method_types: &HashMap<u16, String>,
        bootstrap: u16,
        name: &str,
        descriptor: &str,
    ) -> Result<Option<String>, RemapError> {
        let Some((handle, arguments)) = bootstrap_methods.get(usize::from(bootstrap)) else {
            return Err(self.malformed(format!("missing bootstrap method {bootstrap}")));
        };
        if !self.is_lambda_metafactory(*handle) {
            return Ok(None);
        }
        let Some(interface) = descriptor.rsplit_once(")L").and_then(|(_, tail)| tail.strip_suffix(';')) else {
            return Ok(None);
        };
        let Some(sam_descriptor) = arguments.first().and_then(|argument| method_types.get(argument)) else {
            return Ok(None);
        };
        Ok(self.resolver.method(interface, name, sam_descriptor))
    }

    fn rewrite_member(&mut self, member: &mut RawMember, is_field: bool) -> Result<(), RemapError> {
        let name = self.text(member.name)?;
        let descriptor = self.text(member.descriptor)?;
        let owner = self.this_name.clone();
        let through_hierarchy = self.hook.as_deref().is_some_and(|hook| hook.resolves_private_members_through_hierarchy());
        let mapped_name = if is_field && through_hierarchy {
            self.resolver.field(&owner, &name, &descriptor)
        } else if is_field {
            self.resolver.declared_field(&owner, &name, &descriptor)
        } else if name.starts_with('<') {
            None
        } else if member.access & (ACC_PRIVATE | ACC_STATIC) != 0
            && !self.hook.as_deref().is_some_and(|hook| hook.resolves_private_members_through_hierarchy())
        {
            self.resolver.declared_method(&owner, &name, &descriptor)
        } else {
            self.resolver.method(&owner, &name, &descriptor)
        };
        if let Some(mapped_name) = mapped_name {
            member.name = self.replaced(member.name, &mapped_name)?;
        }
        let mapped_descriptor = self.resolver.descriptor(&descriptor);
        member.descriptor = self.replaced(member.descriptor, &mapped_descriptor)?;
        self.rewrite_attributes(&mut member.attributes)
    }

    fn rewrite_attributes(&mut self, attributes: &mut [RawAttribute]) -> Result<(), RemapError> {
        for attribute in attributes.iter_mut() {
            let name = self.text(attribute.name)?;
            let mut data = std::mem::take(&mut attribute.data);
            self.rewrite_attribute(&name, &mut data)?;
            attribute.data = data;
        }
        Ok(())
    }

    fn rewrite_attribute(&mut self, name: &str, data: &mut [u8]) -> Result<(), RemapError> {
        match name {
            "Signature" => self.patch_utf8(data, 0, |resolver, text| resolver.signature(text)),
            "Code" => self.rewrite_code(data),
            "InnerClasses" => self.rewrite_inner_classes(data),
            "EnclosingMethod" => self.rewrite_enclosing_method(data),
            "Record" => self.rewrite_record(data),
            "RuntimeVisibleAnnotations" | "RuntimeInvisibleAnnotations" => {
                let mut offset = 0;
                self.annotations(data, &mut offset)
            }
            "RuntimeVisibleParameterAnnotations" | "RuntimeInvisibleParameterAnnotations" => {
                let parameters = *data.first().ok_or_else(|| self.malformed("empty parameter annotations"))?;
                let mut offset = 1;
                for _ in 0..parameters {
                    self.annotations(data, &mut offset)?;
                }
                Ok(())
            }
            "RuntimeVisibleTypeAnnotations" | "RuntimeInvisibleTypeAnnotations" => self.type_annotations(data),
            "AnnotationDefault" => {
                let mut offset = 0;
                self.element_value(data, &mut offset, "")
            }
            _ => Ok(()),
        }
    }

    fn patch_utf8(&mut self, data: &mut [u8], offset: usize, transform: impl Fn(&MemberResolver<'_>, &str) -> String) -> Result<(), RemapError> {
        let index = read_u16(data, offset).ok_or_else(|| self.malformed("truncated attribute"))?;
        let original = self.text(index)?;
        let mapped = transform(&*self.resolver, &original);
        let replacement = self.replaced(index, &mapped)?;
        write_u16(data, offset, replacement);
        Ok(())
    }

    fn rewrite_code(&mut self, data: &mut [u8]) -> Result<(), RemapError> {
        let label = self.class_label.clone();
        let truncated = || RemapError::Malformed { class: label.clone(), reason: "truncated Code attribute".into() };
        let code_length = read_u32(data, 4).ok_or_else(truncated)?;
        let mut offset = 8 + code_length;
        let exceptions = usize::from(read_u16(data, offset).ok_or_else(truncated)?);
        offset += 2 + exceptions * 8;
        let count = read_u16(data, offset).ok_or_else(truncated)?;
        offset += 2;
        for _ in 0..count {
            let name_index = read_u16(data, offset).ok_or_else(truncated)?;
            let length = read_u32(data, offset + 2).ok_or_else(truncated)?;
            let start = offset + 6;
            let end = start.checked_add(length).filter(|&end| end <= data.len()).ok_or_else(truncated)?;
            let name = self.text(name_index)?;
            match name.as_str() {
                "LocalVariableTable" | "LocalVariableTypeTable" => {
                    let entries = usize::from(read_u16(data, start).ok_or_else(truncated)?);
                    for entry in 0..entries {
                        let descriptor_offset = start + 2 + entry * 10 + 6;
                        if name == "LocalVariableTable" {
                            self.patch_utf8(data, descriptor_offset, |resolver, text| resolver.descriptor(text))?;
                        } else {
                            self.patch_utf8(data, descriptor_offset, |resolver, text| resolver.signature(text))?;
                        }
                    }
                }
                "RuntimeVisibleTypeAnnotations" | "RuntimeInvisibleTypeAnnotations" => {
                    self.type_annotations(&mut data[start..end])?;
                }
                _ => {}
            }
            offset = end;
        }
        Ok(())
    }

    fn rewrite_inner_classes(&mut self, data: &mut [u8]) -> Result<(), RemapError> {
        let count = usize::from(read_u16(data, 0).ok_or_else(|| self.malformed("truncated InnerClasses"))?);
        for entry in 0..count {
            let base = 2 + entry * 8;
            let inner = read_u16(data, base).ok_or_else(|| self.malformed("truncated InnerClasses"))?;
            let simple_name = read_u16(data, base + 4).ok_or_else(|| self.malformed("truncated InnerClasses"))?;
            if simple_name == 0 {
                continue;
            }
            let original = self.original_class(inner)?;
            let Some(mapped) = self.resolver.mapped_class(&original) else { continue };
            let Some((_, simple)) = mapped.rsplit_once('$') else { continue };
            let simple = simple.to_owned();
            let replacement = self.replaced(simple_name, &simple)?;
            write_u16(data, base + 4, replacement);
        }
        Ok(())
    }

    fn rewrite_enclosing_method(&mut self, data: &mut [u8]) -> Result<(), RemapError> {
        let class = read_u16(data, 0).ok_or_else(|| self.malformed("truncated EnclosingMethod"))?;
        let method = read_u16(data, 2).ok_or_else(|| self.malformed("truncated EnclosingMethod"))?;
        if method == 0 {
            return Ok(());
        }
        let owner = self.original_class(class)?;
        let (name, descriptor) = self.name_and_type_text(method)?;
        let mapped_name = self.resolver.method(&owner, &name, &descriptor).unwrap_or(name);
        let mapped_descriptor = self.resolver.descriptor(&descriptor);
        let replacement = self.name_and_type(&mapped_name, &mapped_descriptor)?;
        write_u16(data, 2, replacement);
        Ok(())
    }

    fn rewrite_record(&mut self, data: &mut [u8]) -> Result<(), RemapError> {
        let label = self.class_label.clone();
        let truncated = || RemapError::Malformed { class: label.clone(), reason: "truncated Record attribute".into() };
        let count = read_u16(data, 0).ok_or_else(truncated)?;
        let mut offset = 2;
        for _ in 0..count {
            let name = self.text(read_u16(data, offset).ok_or_else(truncated)?)?;
            let descriptor = self.text(read_u16(data, offset + 2).ok_or_else(truncated)?)?;
            if let Some(mapped) = self.resolver.declared_field(&self.this_name, &name, &descriptor) {
                let index = read_u16(data, offset).ok_or_else(truncated)?;
                let replacement = self.replaced(index, &mapped)?;
                write_u16(data, offset, replacement);
            }
            self.patch_utf8(data, offset + 2, |resolver, text| resolver.descriptor(text))?;
            let attributes = read_u16(data, offset + 4).ok_or_else(truncated)?;
            offset += 6;
            for _ in 0..attributes {
                let name_index = read_u16(data, offset).ok_or_else(truncated)?;
                let length = read_u32(data, offset + 2).ok_or_else(truncated)?;
                let start = offset + 6;
                let end = start.checked_add(length).filter(|&end| end <= data.len()).ok_or_else(truncated)?;
                let name = self.text(name_index)?;
                self.rewrite_attribute(&name, &mut data[start..end])?;
                offset = end;
            }
        }
        Ok(())
    }

    fn annotations(&mut self, data: &mut [u8], offset: &mut usize) -> Result<(), RemapError> {
        let count = read_u16(data, *offset).ok_or_else(|| self.malformed("truncated annotations"))?;
        *offset += 2;
        for _ in 0..count {
            self.annotation(data, offset)?;
        }
        Ok(())
    }

    fn annotation(&mut self, data: &mut [u8], offset: &mut usize) -> Result<(), RemapError> {
        let label = self.class_label.clone();
        let truncated = || RemapError::Malformed { class: label.clone(), reason: "truncated annotation".into() };
        let type_index = read_u16(data, *offset).ok_or_else(truncated)?;
        let annotation_type = self.text(type_index)?;
        self.patch_utf8(data, *offset, |resolver, text| resolver.descriptor(text))?;
        let pairs = read_u16(data, *offset + 2).ok_or_else(truncated)?;
        *offset += 4;
        self.annotation_stack.push(annotation_type);
        for _ in 0..pairs {
            let element = self.text(read_u16(data, *offset).ok_or_else(truncated)?)?;
            *offset += 2;
            self.element_value(data, offset, &element)?;
        }
        self.annotation_stack.pop();
        Ok(())
    }

    fn element_value(&mut self, data: &mut [u8], offset: &mut usize, element: &str) -> Result<(), RemapError> {
        let label = self.class_label.clone();
        let truncated = || RemapError::Malformed { class: label.clone(), reason: "truncated element value".into() };
        let tag = *data.get(*offset).ok_or_else(truncated)?;
        *offset += 1;
        match tag {
            b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' => *offset += 2,
            b's' => {
                self.string_value(data, *offset, element)?;
                *offset += 2;
            }
            b'e' => {
                let type_index = read_u16(data, *offset).ok_or_else(truncated)?;
                let enum_type = self.text(type_index)?;
                let constant_index = read_u16(data, *offset + 2).ok_or_else(truncated)?;
                let constant = self.text(constant_index)?;
                if let Some(owner) = enum_type.strip_prefix('L').and_then(|t| t.strip_suffix(';'))
                    && let Some(mapped) = self.resolver.field(owner, &constant, &enum_type)
                {
                    let replacement = self.replaced(constant_index, &mapped)?;
                    write_u16(data, *offset + 2, replacement);
                }
                self.patch_utf8(data, *offset, |resolver, text| resolver.descriptor(text))?;
                *offset += 4;
            }
            b'c' => {
                self.patch_utf8(data, *offset, |resolver, text| resolver.descriptor(text))?;
                *offset += 2;
            }
            b'@' => self.annotation(data, offset)?,
            b'[' => {
                let count = read_u16(data, *offset).ok_or_else(truncated)?;
                *offset += 2;
                for _ in 0..count {
                    self.element_value(data, offset, element)?;
                }
            }
            other => return Err(self.malformed(format!("unknown element value tag {other}"))),
        }
        Ok(())
    }

    fn string_value(&mut self, data: &mut [u8], offset: usize, element: &str) -> Result<(), RemapError> {
        if self.hook.is_none() {
            return Ok(());
        }
        let Some(annotation) = self.annotation_stack.last().cloned() else { return Ok(()) };
        let index = read_u16(data, offset).ok_or_else(|| self.malformed("truncated string value"))?;
        let value = self.text(index)?;
        let mapped = match self.hook.as_deref_mut() {
            Some(hook) => hook.remap(&annotation, element, &value, self.resolver),
            None => None,
        };
        if let Some(mapped) = mapped {
            let replacement = self.replaced(index, &mapped)?;
            write_u16(data, offset, replacement);
        }
        Ok(())
    }

    fn type_annotations(&mut self, data: &mut [u8]) -> Result<(), RemapError> {
        let label = self.class_label.clone();
        let truncated = || RemapError::Malformed { class: label.clone(), reason: "truncated type annotation".into() };
        let count = read_u16(data, 0).ok_or_else(truncated)?;
        let mut offset = 2;
        for _ in 0..count {
            let target = *data.get(offset).ok_or_else(truncated)?;
            offset += 1;
            offset += match target {
                0x00 | 0x01 | 0x16 => 1,
                0x10 | 0x17 | 0x42 | 0x43..=0x46 => 2,
                0x11 | 0x12 => 2,
                0x13..=0x15 => 0,
                0x40 | 0x41 => 2 + usize::from(read_u16(data, offset).ok_or_else(truncated)?) * 6,
                0x47..=0x4B => 3,
                other => return Err(self.malformed(format!("unknown type annotation target {other:#x}"))),
            };
            let path_length = usize::from(*data.get(offset).ok_or_else(truncated)?);
            offset += 1 + path_length * 2;
            self.annotation(data, &mut offset)?;
        }
        Ok(())
    }
}
