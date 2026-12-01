use std::collections::HashMap;

use crate::descriptor::remap_descriptor;
use crate::MappingError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterEntry {
    pub index: u16,
    pub names: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberEntry {
    pub names: Vec<Option<String>>,
    pub descriptor: String,
    pub parameters: Vec<ParameterEntry>,
}

impl MemberEntry {
    pub fn name(&self, namespace: usize) -> Option<&str> {
        self.names.get(namespace).and_then(Option::as_deref)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClassEntry {
    pub names: Vec<Option<String>>,
    pub fields: Vec<MemberEntry>,
    pub methods: Vec<MemberEntry>,
}

impl ClassEntry {
    pub fn name(&self, namespace: usize) -> Option<&str> {
        self.names.get(namespace).and_then(Option::as_deref)
    }
}

#[derive(Debug, Clone, Default)]
pub struct MappingTree {
    namespaces: Vec<String>,
    classes: Vec<ClassEntry>,
    index: HashMap<String, usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeReport {
    pub matched_classes: usize,
    pub added_classes: usize,
    pub unmatched_members: usize,
    pub conflicts: Vec<String>,
}

impl MappingTree {
    pub fn new(namespaces: Vec<String>) -> Result<Self, MappingError> {
        if namespaces.len() < 2 {
            return Err(MappingError::at(0, "a mapping needs at least two namespaces"));
        }
        for (position, namespace) in namespaces.iter().enumerate() {
            if namespaces[..position].contains(namespace) {
                return Err(MappingError::at(0, format!("namespace {namespace} is listed twice")));
            }
        }
        Ok(Self { namespaces, classes: Vec::new(), index: HashMap::new() })
    }

    pub fn namespaces(&self) -> &[String] {
        &self.namespaces
    }

    pub fn namespace(&self, name: &str) -> Option<usize> {
        self.namespaces.iter().position(|namespace| namespace == name)
    }

    pub fn classes(&self) -> &[ClassEntry] {
        &self.classes
    }

    pub fn class(&self, primary_name: &str) -> Option<&ClassEntry> {
        self.index.get(primary_name).map(|&position| &self.classes[position])
    }

    pub(crate) fn push_class(&mut self, entry: ClassEntry) -> Result<usize, MappingError> {
        let primary = entry.name(0).ok_or_else(|| MappingError::at(0, "class without a primary name"))?.to_owned();
        if self.index.contains_key(&primary) {
            return Err(MappingError::at(0, format!("class {primary} is mapped twice")));
        }
        self.index.insert(primary, self.classes.len());
        self.classes.push(entry);
        Ok(self.classes.len() - 1)
    }

    pub(crate) fn class_mut(&mut self, position: usize) -> &mut ClassEntry {
        &mut self.classes[position]
    }

    pub fn class_names(&self, from: usize, to: usize) -> HashMap<&str, &str> {
        self.classes
            .iter()
            .filter_map(|class| Some((class.name(from)?, class.name(to).or(class.name(from))?)))
            .collect()
    }

    pub fn duplicate_names(&self) -> Vec<String> {
        let mut problems = Vec::new();
        for (namespace_index, namespace) in self.namespaces.iter().enumerate() {
            let mut seen: HashMap<&str, &str> = HashMap::new();
            for class in &self.classes {
                let (Some(name), Some(primary)) = (class.name(namespace_index), class.name(0)) else { continue };
                if let Some(previous) = seen.insert(name, primary) {
                    problems.push(format!("{namespace}: {previous} and {primary} both map to class {name}"));
                }
            }
        }
        problems
    }

    pub fn merge(&mut self, other: &MappingTree) -> Result<MergeReport, MappingError> {
        let shared = other.namespaces.first().cloned().unwrap_or_default();
        let shared_here = self
            .namespace(&shared)
            .ok_or_else(|| MappingError::at(0, format!("cannot merge: namespace {shared} is not in this mapping")))?;
        let added: Vec<(usize, String)> = other
            .namespaces
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, namespace)| self.namespace(namespace).is_none())
            .map(|(position, namespace)| (position, namespace.clone()))
            .collect();
        if added.is_empty() {
            return Err(MappingError::at(0, "cannot merge: the other mapping adds no namespaces"));
        }
        let width = self.namespaces.len() + added.len();
        for class in &mut self.classes {
            class.names.resize(width, None);
            for member in class.fields.iter_mut().chain(class.methods.iter_mut()) {
                member.names.resize(width, None);
                for parameter in &mut member.parameters {
                    parameter.names.resize(width, None);
                }
            }
        }
        self.namespaces.extend(added.iter().map(|(_, namespace)| namespace.clone()));
        let first_new = width - added.len();

        let lookup: HashMap<String, usize> = self
            .classes
            .iter()
            .enumerate()
            .filter_map(|(position, class)| Some((class.name(shared_here)?.to_owned(), position)))
            .collect();
        let shared_to_primary = self.class_names(shared_here, 0);
        let shared_to_primary: HashMap<String, String> =
            shared_to_primary.into_iter().map(|(a, b)| (a.to_owned(), b.to_owned())).collect();

        let mut report = MergeReport::default();
        for other_class in &other.classes {
            let Some(shared_name) = other_class.name(0) else { continue };
            let extra = |names: &[Option<String>]| -> Vec<Option<String>> {
                added.iter().map(|(position, _)| names.get(*position).cloned().flatten()).collect()
            };
            let position = match lookup.get(shared_name) {
                Some(&position) => {
                    report.matched_classes += 1;
                    position
                }
                None => {
                    report.added_classes += 1;
                    let mut names = vec![None; width];
                    names[shared_here] = Some(shared_name.to_owned());
                    names[0] = Some(shared_name.to_owned());
                    let entry = ClassEntry { names, fields: Vec::new(), methods: Vec::new() };
                    match self.push_class(entry) {
                        Ok(position) => position,
                        Err(error) => {
                            report.conflicts.push(error.message);
                            continue;
                        }
                    }
                }
            };
            let class = &mut self.classes[position];
            for (offset, name) in extra(&other_class.names).into_iter().enumerate() {
                class.names[first_new + offset] = name;
            }
            for (other_members, members) in [(&other_class.fields, &mut class.fields), (&other_class.methods, &mut class.methods)] {
                for other_member in other_members {
                    let Some(member_name) = other_member.name(0) else { continue };
                    let descriptor = remap_descriptor(&other_member.descriptor, |name| shared_to_primary.get(name).map(String::as_str));
                    let existing = members
                        .iter_mut()
                        .find(|member| member.name(shared_here) == Some(member_name) && member.descriptor == descriptor);
                    let member = match existing {
                        Some(member) => member,
                        None => {
                            report.unmatched_members += 1;
                            let mut names = vec![None; width];
                            names[shared_here] = Some(member_name.to_owned());
                            names[0] = Some(member_name.to_owned());
                            members.push(MemberEntry { names, descriptor: descriptor.into_owned(), parameters: Vec::new() });
                            let last = members.len() - 1;
                            &mut members[last]
                        }
                    };
                    for (offset, name) in extra(&other_member.names).into_iter().enumerate() {
                        member.names[first_new + offset] = name;
                    }
                    for other_parameter in &other_member.parameters {
                        let parameter = match member.parameters.iter_mut().find(|p| p.index == other_parameter.index) {
                            Some(parameter) => parameter,
                            None => {
                                member.parameters.push(ParameterEntry { index: other_parameter.index, names: vec![None; width] });
                                let last = member.parameters.len() - 1;
                                &mut member.parameters[last]
                            }
                        };
                        for (offset, name) in extra(&other_parameter.names).into_iter().enumerate() {
                            parameter.names[first_new + offset] = name;
                        }
                    }
                }
            }
        }
        Ok(report)
    }
}
