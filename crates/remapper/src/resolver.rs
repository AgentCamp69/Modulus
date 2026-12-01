use std::collections::HashMap;

use modulus_mappings::{remap_descriptor, remap_signature};

use crate::{ClassHierarchy, Remapping};

pub struct MemberResolver<'a> {
    remapping: &'a Remapping,
    hierarchy: &'a ClassHierarchy,
    field_cache: HashMap<(String, String, String), Option<String>>,
    method_cache: HashMap<(String, String, String), Option<String>>,
}

impl<'a> MemberResolver<'a> {
    pub fn new(remapping: &'a Remapping, hierarchy: &'a ClassHierarchy) -> Self {
        Self { remapping, hierarchy, field_cache: HashMap::new(), method_cache: HashMap::new() }
    }

    pub fn class(&self, name: &str) -> String {
        if name.starts_with('[') {
            return self.descriptor(name);
        }
        self.remapping.class(name).unwrap_or(name).to_owned()
    }

    pub fn mapped_class(&self, name: &str) -> Option<&'a str> {
        self.remapping.class(name)
    }

    pub fn descriptor(&self, descriptor: &str) -> String {
        remap_descriptor(descriptor, |name| self.remapping.class(name)).into_owned()
    }

    pub fn signature(&self, signature: &str) -> String {
        remap_signature(signature, |name| self.remapping.class(name)).into_owned()
    }

    pub fn field(&mut self, owner: &str, name: &str, descriptor: &str) -> Option<String> {
        let key = (owner.to_owned(), name.to_owned(), descriptor.to_owned());
        if let Some(cached) = self.field_cache.get(&key) {
            return cached.clone();
        }
        let found = self
            .hierarchy
            .ancestors(owner)
            .find_map(|class| self.remapping.declared_field(class, name, descriptor))
            .map(str::to_owned);
        self.field_cache.insert(key, found.clone());
        found
    }

    pub fn method(&mut self, owner: &str, name: &str, descriptor: &str) -> Option<String> {
        if name.starts_with('<') {
            return None;
        }
        let key = (owner.to_owned(), name.to_owned(), descriptor.to_owned());
        if let Some(cached) = self.method_cache.get(&key) {
            return cached.clone();
        }
        let found = self
            .hierarchy
            .ancestors(owner)
            .find_map(|class| self.remapping.declared_method(class, name, descriptor))
            .map(str::to_owned);
        self.method_cache.insert(key, found.clone());
        found
    }

    pub fn method_by_name(&self, owner: &str, name: &str) -> Result<Option<String>, Vec<String>> {
        for class in self.hierarchy.ancestors(owner) {
            if let Some(candidates) = self.remapping.declared_method_names(class, name) {
                return match candidates {
                    [single] => Ok(Some(single.clone())),
                    many => Err(many.to_vec()),
                };
            }
        }
        Ok(None)
    }

    pub fn field_by_name(&self, owner: &str, name: &str) -> Option<String> {
        self.hierarchy.ancestors(owner).find_map(|class| self.remapping.any_field(class, name)).map(str::to_owned)
    }

    pub fn declared_field(&self, owner: &str, name: &str, descriptor: &str) -> Option<String> {
        self.remapping.declared_field(owner, name, descriptor).map(str::to_owned)
    }

    pub fn declared_method(&self, owner: &str, name: &str, descriptor: &str) -> Option<String> {
        self.remapping.declared_method(owner, name, descriptor).map(str::to_owned)
    }
}
