use std::collections::HashMap;

use modulus_mappings::{MappingTree, remap_descriptor};

use crate::RemapError;

#[derive(Debug, Default, Clone)]
pub struct Remapping {
    classes: HashMap<String, String>,
    fields: HashMap<(String, String), Vec<(String, String)>>,
    methods: HashMap<(String, String, String), String>,
    methods_by_name: HashMap<(String, String), Vec<String>>,
}

fn resolved(names: &[Option<String>], namespace: usize) -> Option<&str> {
    names[..=namespace.min(names.len().saturating_sub(1))].iter().rev().find_map(Option::as_deref)
}

fn resolved_member(names: &[Option<String>], namespace: usize) -> Option<&str> {
    if namespace == 0 {
        return names.first().and_then(Option::as_deref);
    }
    names[1..=namespace.min(names.len().saturating_sub(1))].iter().rev().find_map(Option::as_deref)
}

impl Remapping {
    pub fn between(tree: &MappingTree, from: &str, to: &str) -> Result<Self, RemapError> {
        let namespace = |name: &str| tree.namespace(name).ok_or_else(|| RemapError::UnknownNamespace(name.to_owned()));
        let (from, to) = (namespace(from)?, namespace(to)?);
        let primary_to_from: HashMap<&str, &str> = tree
            .classes()
            .iter()
            .filter_map(|class| Some((class.name(0)?, resolved(&class.names, from)?)))
            .collect();
        let mut remapping = Remapping::default();
        for class in tree.classes() {
            let (Some(owner), Some(target)) = (resolved(&class.names, from), resolved(&class.names, to)) else { continue };
            if owner != target {
                remapping.classes.insert(owner.to_owned(), target.to_owned());
            }
            for field in &class.fields {
                let (Some(name), Some(mapped)) = (resolved(&field.names, from), resolved_member(&field.names, to)) else { continue };
                if name == mapped {
                    continue;
                }
                let descriptor = remap_descriptor(&field.descriptor, |n| primary_to_from.get(n).copied()).into_owned();
                remapping
                    .fields
                    .entry((owner.to_owned(), name.to_owned()))
                    .or_default()
                    .push((descriptor, mapped.to_owned()));
            }
            for method in &class.methods {
                let (Some(name), Some(mapped)) = (resolved(&method.names, from), resolved_member(&method.names, to)) else { continue };
                if name == mapped {
                    continue;
                }
                let descriptor = remap_descriptor(&method.descriptor, |n| primary_to_from.get(n).copied()).into_owned();
                remapping.methods.insert((owner.to_owned(), name.to_owned(), descriptor), mapped.to_owned());
                let candidates = remapping.methods_by_name.entry((owner.to_owned(), name.to_owned())).or_default();
                if !candidates.iter().any(|candidate| candidate == mapped) {
                    candidates.push(mapped.to_owned());
                }
            }
        }
        Ok(remapping)
    }

    pub fn class(&self, name: &str) -> Option<&str> {
        self.classes.get(name).map(String::as_str)
    }

    pub fn mapped_classes(&self) -> impl Iterator<Item = &str> {
        self.classes.keys().map(String::as_str)
    }

    pub(crate) fn declared_field(&self, owner: &str, name: &str, descriptor: &str) -> Option<&str> {
        let candidates = self.fields.get(&(owner.to_owned(), name.to_owned()))?;
        candidates
            .iter()
            .find(|(candidate, _)| candidate == descriptor)
            .or_else(|| if candidates.len() == 1 { candidates.first() } else { None })
            .map(|(_, mapped)| mapped.as_str())
    }

    pub(crate) fn any_field(&self, owner: &str, name: &str) -> Option<&str> {
        match self.fields.get(&(owner.to_owned(), name.to_owned()))?.as_slice() {
            [(_, mapped)] => Some(mapped),
            _ => None,
        }
    }

    pub(crate) fn declared_method_names(&self, owner: &str, name: &str) -> Option<&[String]> {
        self.methods_by_name.get(&(owner.to_owned(), name.to_owned())).map(Vec::as_slice)
    }

    pub(crate) fn declared_method(&self, owner: &str, name: &str, descriptor: &str) -> Option<&str> {
        self.methods.get(&(owner.to_owned(), name.to_owned(), descriptor.to_owned())).map(String::as_str)
    }
}
