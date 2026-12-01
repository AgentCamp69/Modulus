use std::collections::HashMap;

use modulus_classfile::{ConstantPool, RawAttribute, RawClass};

use crate::{MemberResolver, StringValueHook};

const MIXIN: &str = "Lorg/spongepowered/asm/mixin/Mixin;";
const AT: &str = "Lorg/spongepowered/asm/mixin/injection/At;";
const ACCESSOR: &str = "Lorg/spongepowered/asm/mixin/gen/Accessor;";
const INVOKER: &str = "Lorg/spongepowered/asm/mixin/gen/Invoker;";
const INJECTOR_PACKAGES: [&str; 2] = ["Lorg/spongepowered/asm/mixin/injection/", "Lcom/llamalad7/mixinextras/injector/"];

#[derive(Debug, Clone, PartialEq)]
enum Element {
    Text(String),
    Class(String),
    Nested(Annotation),
    Array(Vec<Element>),
    Other,
}

#[derive(Debug, Clone, PartialEq)]
struct Annotation {
    descriptor: String,
    elements: Vec<(String, Element)>,
}

impl Annotation {
    fn element(&self, name: &str) -> Option<&Element> {
        self.elements.iter().find(|(element, _)| element == name).map(|(_, value)| value)
    }
}

struct AnnotationReader<'a> {
    data: &'a [u8],
    offset: usize,
    pool: &'a ConstantPool,
}

impl AnnotationReader<'_> {
    fn u8(&mut self) -> Option<u8> {
        let value = *self.data.get(self.offset)?;
        self.offset += 1;
        Some(value)
    }

    fn u16(&mut self) -> Option<u16> {
        let bytes = self.data.get(self.offset..self.offset + 2)?;
        self.offset += 2;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn text(&mut self) -> Option<String> {
        let index = self.u16()?;
        self.pool.utf8(index).ok().map(str::to_owned)
    }

    fn annotations(&mut self) -> Option<Vec<Annotation>> {
        let count = self.u16()?;
        (0..count).map(|_| self.annotation()).collect()
    }

    fn annotation(&mut self) -> Option<Annotation> {
        let descriptor = self.text()?;
        let count = self.u16()?;
        let mut elements = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let name = self.text()?;
            elements.push((name, self.element()?));
        }
        Some(Annotation { descriptor, elements })
    }

    fn element(&mut self) -> Option<Element> {
        match self.u8()? {
            b's' => self.text().map(Element::Text),
            b'c' => self.text().map(Element::Class),
            b'e' => {
                self.u16()?;
                self.u16()?;
                Some(Element::Other)
            }
            b'@' => self.annotation().map(Element::Nested),
            b'[' => {
                let count = self.u16()?;
                (0..count).map(|_| self.element()).collect::<Option<Vec<_>>>().map(Element::Array)
            }
            _ => {
                self.u16()?;
                Some(Element::Other)
            }
        }
    }
}

fn invisible_annotations(attributes: &[RawAttribute], pool: &ConstantPool) -> Vec<Annotation> {
    attributes
        .iter()
        .filter(|attribute| {
            matches!(pool.utf8(attribute.name), Ok("RuntimeInvisibleAnnotations" | "RuntimeVisibleAnnotations"))
        })
        .filter_map(|attribute| AnnotationReader { data: &attribute.data, offset: 0, pool }.annotations())
        .flatten()
        .collect()
}

fn strings(element: Option<&Element>) -> Vec<&str> {
    match element {
        Some(Element::Text(text)) => vec![text.as_str()],
        Some(Element::Array(items)) => items.iter().filter_map(|item| if let Element::Text(text) = item { Some(text.as_str()) } else { None }).collect(),
        _ => Vec::new(),
    }
}

fn classes(element: Option<&Element>) -> Vec<String> {
    let descriptor_name = |descriptor: &str| descriptor.strip_prefix('L').and_then(|d| d.strip_suffix(';')).map(str::to_owned);
    match element {
        Some(Element::Class(descriptor)) => descriptor_name(descriptor).into_iter().collect(),
        Some(Element::Array(items)) => items
            .iter()
            .filter_map(|item| if let Element::Class(descriptor) = item { descriptor_name(descriptor) } else { None })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn mixin_targets(class: &RawClass) -> Option<Vec<String>> {
    let annotation = invisible_annotations(&class.attributes, &class.constant_pool)
        .into_iter()
        .find(|annotation| annotation.descriptor == MIXIN)?;
    let mut targets = classes(annotation.element("value"));
    targets.extend(strings(annotation.element("targets")).into_iter().map(|target| target.replace('.', "/")));
    Some(targets)
}

#[derive(Debug, Default)]
pub struct MixinHook {
    class_name: String,
    targets: Vec<String>,
    implicit_members: Vec<(String, bool)>,
    errors: Vec<String>,
}

struct Selector<'a> {
    owner: Option<&'a str>,
    name: &'a str,
    descriptor: Option<&'a str>,
    field_descriptor: Option<&'a str>,
}

fn parse_selector(selector: &str) -> Option<Selector<'_>> {
    if selector.is_empty() || selector.contains(['*', '{', ' ']) || selector.starts_with('/') {
        return None;
    }
    let (owner, rest) = match selector.strip_prefix('L').and_then(|tail| tail.split_once(';')) {
        Some((owner, rest)) if !owner.contains('(') => (Some(owner), rest),
        _ => (None, selector),
    };
    if let Some((name, descriptor)) = rest.split_once(':') {
        return Some(Selector { owner, name, descriptor: None, field_descriptor: Some(descriptor) });
    }
    match rest.find('(') {
        Some(start) => Some(Selector { owner, name: &rest[..start], descriptor: Some(&rest[start..]), field_descriptor: None }),
        None => Some(Selector { owner, name: rest, descriptor: None, field_descriptor: None }),
    }
}

impl MixinHook {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_mixin(&self) -> bool {
        !self.targets.is_empty()
    }

    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }

    pub fn check_implicit_members(&mut self, resolver: &MemberResolver<'_>) {
        for (name, is_field) in std::mem::take(&mut self.implicit_members) {
            for target in &self.targets {
                let mapped = if is_field {
                    resolver.field_by_name(target, &name)
                } else {
                    resolver.method_by_name(target, &name).ok().flatten()
                };
                if mapped.is_some_and(|mapped| mapped != name) {
                    self.errors.push(format!(
                        "{}: @{} for {name} relies on the method name; give it an explicit value so it can be remapped",
                        self.class_name,
                        if is_field { "Accessor" } else { "Invoker" }
                    ));
                }
            }
        }
    }

    fn remap_member(&mut self, selector: &str, resolver: &mut MemberResolver<'_>, field_hint: bool) -> Option<String> {
        let Some(parsed) = parse_selector(selector) else {
            self.errors.push(format!("{}: cannot remap selector {selector:?}; wildcards and regular expressions are not supported", self.class_name));
            return None;
        };
        if parsed.name.starts_with('<') {
            let descriptor = resolver.descriptor(parsed.descriptor?);
            let rendered = format!("{}{}{descriptor}", self.render_owner(parsed.owner, resolver), parsed.name);
            return (rendered != selector).then_some(rendered);
        }
        let owners: Vec<String> = match parsed.owner {
            Some(owner) => vec![owner.to_owned()],
            None => self.targets.clone(),
        };
        let mut mapped_name = None;
        for owner in &owners {
            let found = if let Some(descriptor) = parsed.field_descriptor {
                resolver.field(owner, parsed.name, descriptor)
            } else if let Some(descriptor) = parsed.descriptor {
                resolver.method(owner, parsed.name, descriptor)
            } else if field_hint {
                resolver.field_by_name(owner, parsed.name)
            } else {
                match resolver.method_by_name(owner, parsed.name) {
                    Ok(found) => found,
                    Err(candidates) => {
                        self.errors.push(format!(
                            "{}: selector {selector:?} is ambiguous in {owner} (runtime names {}); add a descriptor",
                            self.class_name,
                            candidates.join(", ")
                        ));
                        return None;
                    }
                }
            };
            if found.is_some() {
                mapped_name = found;
                break;
            }
        }
        let name = mapped_name.unwrap_or_else(|| parsed.name.to_owned());
        let owner = self.render_owner(parsed.owner, resolver);
        let rendered = match (parsed.descriptor, parsed.field_descriptor) {
            (Some(descriptor), _) => format!("{owner}{name}{}", resolver.descriptor(descriptor)),
            (None, Some(descriptor)) => format!("{owner}{name}:{}", resolver.descriptor(descriptor)),
            (None, None) => format!("{owner}{name}"),
        };
        (rendered != selector).then_some(rendered)
    }

    fn render_owner(&self, owner: Option<&str>, resolver: &MemberResolver<'_>) -> String {
        owner.map(|owner| format!("L{};", resolver.class(owner))).unwrap_or_default()
    }
}

impl StringValueHook for MixinHook {
    fn prepare(&mut self, class: &RawClass, original_class_names: &HashMap<u16, String>) {
        self.class_name = original_class_names.get(&class.this_class).cloned().unwrap_or_default();
        self.targets = mixin_targets(class).unwrap_or_default();
        self.implicit_members.clear();
        if self.targets.is_empty() {
            return;
        }
        for method in &class.methods {
            let Ok(method_name) = class.constant_pool.utf8(method.name) else { continue };
            for annotation in invisible_annotations(&method.attributes, &class.constant_pool) {
                let is_field = match annotation.descriptor.as_str() {
                    ACCESSOR => true,
                    INVOKER => false,
                    _ => continue,
                };
                if annotation.element("value").is_some() {
                    continue;
                }
                let stripped = ["get", "is", "set", "call", "invoke"]
                    .iter()
                    .find_map(|prefix| method_name.strip_prefix(prefix))
                    .filter(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()));
                if let Some(rest) = stripped {
                    let mut chars = rest.chars();
                    let first = chars.next().map(|c| c.to_ascii_lowercase()).unwrap_or_default();
                    self.implicit_members.push((format!("{first}{}", chars.as_str()), is_field));
                }
            }
        }
    }

    fn resolves_private_members_through_hierarchy(&self) -> bool {
        self.is_mixin()
    }

    fn remap(&mut self, annotation: &str, element: &str, value: &str, resolver: &mut MemberResolver<'_>) -> Option<String> {
        if !self.is_mixin() {
            return None;
        }
        match (annotation, element) {
            (MIXIN, "targets") => {
                let internal = value.replace('.', "/");
                let mapped = resolver.mapped_class(&internal)?;
                Some(if value.contains('.') { mapped.replace('/', ".") } else { mapped.to_owned() })
            }
            (AT, "target") => self.remap_member(value, resolver, false),
            (ACCESSOR, "value") => self.remap_member(value, resolver, true),
            (INVOKER, "value") => self.remap_member(value, resolver, false),
            (annotation, "method") if INJECTOR_PACKAGES.iter().any(|package| annotation.starts_with(package)) => {
                self.remap_member(value, resolver, false)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_selector;

    #[test]
    fn parses_selector_forms() {
        let full = parse_selector("Lnet/minecraft/server/MinecraftServer;tickServer(Ljava/util/function/BooleanSupplier;)V");
        assert!(full.as_ref().is_some_and(|s| s.owner == Some("net/minecraft/server/MinecraftServer") && s.name == "tickServer"));
        let field = parse_selector("Lnet/minecraft/Foo;count:I");
        assert!(field.as_ref().is_some_and(|s| s.field_descriptor == Some("I")));
        assert!(parse_selector("loadLevel").is_some_and(|s| s.owner.is_none() && s.descriptor.is_none()));
        assert!(parse_selector("load*").is_none());
    }
}
