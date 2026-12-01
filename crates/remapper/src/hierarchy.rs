use std::collections::{HashMap, HashSet, VecDeque};

use modulus_classfile::ClassFile;

#[derive(Debug, Clone, Default)]
pub struct ClassHierarchy {
    parents: HashMap<String, Vec<String>>,
}

impl ClassHierarchy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_class(&mut self, bytes: &[u8]) -> bool {
        let Ok(class) = ClassFile::parse(bytes) else { return false };
        let mut parents = Vec::with_capacity(class.interfaces.len() + 1);
        parents.extend(class.super_name);
        parents.extend(class.interfaces);
        self.parents.insert(class.name, parents);
        true
    }

    pub fn insert(&mut self, name: &str, parents: Vec<String>) {
        self.parents.insert(name.to_owned(), parents);
    }

    pub fn renamed(&self, remapping: &crate::Remapping) -> Self {
        let rename = |name: &str| remapping.class(name).unwrap_or(name).to_owned();
        let parents = self
            .parents
            .iter()
            .map(|(name, parents)| (rename(name), parents.iter().map(|parent| rename(parent)).collect()))
            .collect();
        Self { parents }
    }

    pub fn extend(&mut self, other: &ClassHierarchy) {
        for (name, parents) in &other.parents {
            self.parents.entry(name.clone()).or_insert_with(|| parents.clone());
        }
    }

    pub fn contains(&self, name: &str) -> bool {
        self.parents.contains_key(name)
    }

    pub fn len(&self) -> usize {
        self.parents.len()
    }

    pub fn is_empty(&self) -> bool {
        self.parents.is_empty()
    }

    pub(crate) fn ancestors<'a>(&'a self, start: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        let mut queue: VecDeque<&str> = VecDeque::from([start]);
        let mut seen: HashSet<&str> = HashSet::from([start]);
        std::iter::from_fn(move || {
            let current = queue.pop_front()?;
            for parent in self.parents.get(current).into_iter().flatten() {
                if seen.insert(parent) {
                    queue.push_back(parent);
                }
            }
            Some(current)
        })
    }
}
