use std::collections::HashMap;

use crate::descriptor::java_type_to_descriptor;
use crate::tree::{ClassEntry, MappingTree, MemberEntry};
use crate::MappingError;

struct RawMember {
    java_type: String,
    name: String,
    arguments: Option<String>,
    obfuscated: String,
}

struct RawClass {
    named: String,
    obfuscated: String,
    members: Vec<RawMember>,
}

pub fn parse_proguard(text: &str, obfuscated_namespace: &str, named_namespace: &str) -> Result<MappingTree, MappingError> {
    let raw = read_classes(text)?;
    let named_to_obfuscated: HashMap<&str, &str> =
        raw.iter().map(|class| (class.named.as_str(), class.obfuscated.as_str())).collect();
    let to_obfuscated = |named: &str| named_to_obfuscated.get(named).map_or_else(|| named.to_owned(), |name| (*name).to_owned());

    let mut tree = MappingTree::new(vec![obfuscated_namespace.to_owned(), named_namespace.to_owned()])?;
    for class in &raw {
        let mut entry = ClassEntry {
            names: vec![Some(class.obfuscated.clone()), Some(class.named.clone())],
            fields: Vec::new(),
            methods: Vec::new(),
        };
        for member in &class.members {
            let return_descriptor = java_type_to_descriptor(&member.java_type, to_obfuscated);
            let names = vec![Some(member.obfuscated.clone()), Some(member.name.clone())];
            match &member.arguments {
                None => entry.fields.push(MemberEntry { names, descriptor: return_descriptor, parameters: Vec::new() }),
                Some(arguments) => {
                    let parameters: String = arguments
                        .split(',')
                        .filter(|argument| !argument.is_empty())
                        .map(|argument| java_type_to_descriptor(argument, to_obfuscated))
                        .collect();
                    let descriptor = format!("({parameters}){return_descriptor}");
                    let duplicate = entry
                        .methods
                        .iter()
                        .any(|existing| existing.descriptor == descriptor && existing.names[0] == names[0]);
                    if duplicate {
                        continue;
                    }
                    entry.methods.push(MemberEntry { names, descriptor, parameters: Vec::new() });
                }
            }
        }
        tree.push_class(entry)?;
    }
    Ok(tree)
}

fn read_classes(text: &str) -> Result<Vec<RawClass>, MappingError> {
    let mut classes: Vec<RawClass> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = line.trim_end();
        if trimmed.trim_start().starts_with('#') || trimmed.is_empty() {
            continue;
        }
        let (left, right) = trimmed
            .split_once(" -> ")
            .ok_or_else(|| MappingError::at(number, "expected \"name -> obfuscated\""))?;
        if !line.starts_with(' ') {
            let obfuscated = right
                .strip_suffix(':')
                .ok_or_else(|| MappingError::at(number, "class line must end with ':'"))?;
            classes.push(RawClass {
                named: left.replace('.', "/"),
                obfuscated: obfuscated.replace('.', "/"),
                members: Vec::new(),
            });
            continue;
        }
        let class = classes.last_mut().ok_or_else(|| MappingError::at(number, "member before any class"))?;
        if let Some(member) = parse_member(left.trim(), right, number)? {
            class.members.push(member);
        }
    }
    Ok(classes)
}

fn parse_member(left: &str, obfuscated: &str, line: usize) -> Result<Option<RawMember>, MappingError> {
    let declaration = strip_line_numbers(left);
    let (java_type, rest) = declaration
        .split_once(' ')
        .ok_or_else(|| MappingError::at(line, "member needs a type and a name"))?;
    let (name, arguments) = match rest.split_once('(') {
        Some((name, tail)) => {
            let arguments = tail.split_once(')').map(|(arguments, _)| arguments).unwrap_or(tail);
            (name, Some(arguments.to_owned()))
        }
        None => (rest, None),
    };
    if name.contains('.') {
        return Ok(None);
    }
    Ok(Some(RawMember {
        java_type: java_type.to_owned(),
        name: name.to_owned(),
        arguments,
        obfuscated: obfuscated.to_owned(),
    }))
}

fn strip_line_numbers(declaration: &str) -> &str {
    let mut rest = declaration;
    while let Some((prefix, tail)) = rest.split_once(':') {
        if prefix.is_empty() || !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
            break;
        }
        rest = tail;
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::parse_proguard;

    const SAMPLE: &str = "# comment\nnet.minecraft.world.item.Item -> cvh:\n    int maxStackSize -> c\n    12:15:void <init>(net.minecraft.world.item.Item$Properties) -> <init>\n    20:20:net.minecraft.world.item.ItemStack getDefaultInstance() -> v\n    20:20:net.minecraft.world.item.ItemStack getDefaultInstance() -> v\n    30:31:boolean net.minecraft.Util.helper(int):40:41 -> a\nnet.minecraft.world.item.Item$Properties -> cvh$a:\nnet.minecraft.world.item.ItemStack -> cxp:\n";

    #[test]
    fn converts_named_types_to_obfuscated_descriptors() {
        let tree = parse_proguard(SAMPLE, "official", "named").unwrap_or_else(|error| panic!("{error}"));
        let item = tree.class("cvh").unwrap_or_else(|| panic!("missing class"));
        assert_eq!(item.name(1), Some("net/minecraft/world/item/Item"));
        assert_eq!(item.fields[0].descriptor, "I");
        assert_eq!(item.methods.len(), 2);
        assert_eq!(item.methods[0].descriptor, "(Lcvh$a;)V");
        assert_eq!(item.methods[1].descriptor, "()Lcxp;");
        assert_eq!(item.methods[1].name(1), Some("getDefaultInstance"));
    }
}
