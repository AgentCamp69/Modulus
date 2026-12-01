use std::collections::HashMap;

use modulus_mappings::{MappingTree, remap_descriptor};

use crate::RemapError;

#[derive(Debug, Default, Clone)]
pub struct Remapping {
    classes: HashMap<String, String>,
    fields: HashMap<(String, String), Vec<(String, String)>>,
    methods: HashMap<(String, String, String), String>,
}

fn resolved(names: &[Option<String>], namespace: usize) -> Option<&str> {
    names[..=namespace.min(names.len().saturating_sub(1))].iter().rev().find_map(Option::as_deref)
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
                let (Some(name), Some(mapped)) = (resolved(&field.names, from), resolved(&field.names, to)) else { continue };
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
                let (Some(name), Some(mapped)) = (resolved(&method.names, from), resolved(&method.names, to)) else { continue };
                if name == mapped {
                    continue;
                }
                let descriptor = remap_descriptor(&method.descriptor, |n| primary_to_from.get(n).copied()).into_owned();
                remapping.methods.insert((owner.to_owned(), name.to_owned(), descriptor), mapped.to_owned());
            }
        }
        Ok(remapping)
    }

    pub fn is_identity(&self) -> bool {
        self.classes.is_empty() && self.fields.is_empty() && self.methods.is_empty()
    }

    pub fn class(&self, name: &str) -> Option<&str> {
        self.classes.get(name).map(String::as_str)
    }

    pub fn class_count(&self) -> usize {
        self.classes.len()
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

    pub(crate) fn declared_method(&self, owner: &str, name: &str, descriptor: &str) -> Option<&str> {
        self.methods.get(&(owner.to_owned(), name.to_owned(), descriptor.to_owned())).map(String::as_str)
    }
}
