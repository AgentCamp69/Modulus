use crate::tree::{ClassEntry, MappingTree, MemberEntry, ParameterEntry};
use crate::MappingError;

pub fn parse_tiny_v2(text: &str) -> Result<MappingTree, MappingError> {
    let mut lines = text.lines().enumerate().map(|(index, line)| (index + 1, line));
    let (_, header) = lines.next().ok_or_else(|| MappingError::at(1, "empty mapping file"))?;
    let columns: Vec<&str> = header.split('\t').collect();
    if columns.len() < 5 || columns[0] != "tiny" || columns[1] != "2" {
        return Err(MappingError::at(1, "not a Tiny v2 file"));
    }
    let namespaces: Vec<String> = columns[3..].iter().map(|namespace| (*namespace).to_owned()).collect();
    let width = namespaces.len();
    let mut tree = MappingTree::new(namespaces)?;
    let mut escaped = false;
    let mut class: Option<usize> = None;
    let mut member: Option<(bool, usize)> = None;

    for (number, line) in lines {
        let depth = line.bytes().take_while(|&byte| byte == b'\t').count();
        let fields: Vec<&str> = line[depth..].split('\t').collect();
        let names = |from: usize| -> Result<Vec<Option<String>>, MappingError> {
            let raw = fields.get(from..from + width).ok_or_else(|| MappingError::at(number, "missing names"))?;
            raw.iter()
                .map(|name| if name.is_empty() { Ok(None) } else { unescape(name, escaped, number).map(Some) })
                .collect()
        };
        match (depth, fields[0]) {
            (_, "") => {}
            (1, "escaped-names") if class.is_none() => escaped = true,
            (1, _) if class.is_none() => {}
            (0, "c") => {
                let entry = ClassEntry { names: names(1)?, fields: Vec::new(), methods: Vec::new() };
                class = Some(tree.push_class(entry).map_err(|error| MappingError::at(number, error.message))?);
                member = None;
            }
            (1, kind @ ("f" | "m")) => {
                let position = class.ok_or_else(|| MappingError::at(number, "member outside a class"))?;
                let descriptor = fields.get(1).ok_or_else(|| MappingError::at(number, "missing descriptor"))?;
                let entry = MemberEntry { names: names(2)?, descriptor: unescape(descriptor, escaped, number)?, parameters: Vec::new() };
                let owner = tree.class_mut(position);
                let list = if kind == "f" { &mut owner.fields } else { &mut owner.methods };
                list.push(entry);
                member = Some((kind == "f", list.len() - 1));
            }
            (2, "p") => {
                let (Some(position), Some((false, method))) = (class, member) else {
                    return Err(MappingError::at(number, "parameter outside a method"));
                };
                let index = fields
                    .get(1)
                    .and_then(|value| value.parse::<u16>().ok())
                    .ok_or_else(|| MappingError::at(number, "invalid parameter index"))?;
                let parameter = ParameterEntry { index, names: names(2)? };
                tree.class_mut(position).methods[method].parameters.push(parameter);
            }
            (_, "c" | "v") => {}
            (depth, kind) => {
                return Err(MappingError::at(number, format!("unexpected {kind:?} at depth {depth}")));
            }
        }
    }
    Ok(tree)
}

fn unescape(value: &str, escaped: bool, line: usize) -> Result<String, MappingError> {
    if !escaped || !value.contains('\\') {
        return Ok(value.to_owned());
    }
    let mut output = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            output.push(c);
            continue;
        }
        output.push(match chars.next() {
            Some('\\') => '\\',
            Some('n') => '\n',
            Some('r') => '\r',
            Some('t') => '\t',
            Some('0') => '\0',
            _ => return Err(MappingError::at(line, "invalid escape sequence")),
        });
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::parse_tiny_v2;

    const SAMPLE: &str = "tiny\t2\t0\tofficial\tintermediary\tnamed\n\tescaped-names\nc\ta\tnet/minecraft/class_1\tnet/minecraft/Thing\n\tc\ta comment\n\tf\tI\tb\tfield_1\tcount\n\tm\t(La;)V\tc\tmethod_1\tcopyFrom\n\t\tp\t1\t\t\tother\n\t\tc\tdocs\nc\td\tnet/minecraft/class_2\t\n";

    #[test]
    fn parses_classes_members_and_parameters() {
        let tree = parse_tiny_v2(SAMPLE).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(tree.namespaces(), ["official", "intermediary", "named"]);
        let thing = tree.class("a").unwrap_or_else(|| panic!("missing class"));
        assert_eq!(thing.name(2), Some("net/minecraft/Thing"));
        assert_eq!(thing.fields[0].name(2), Some("count"));
        assert_eq!(thing.methods[0].descriptor, "(La;)V");
        assert_eq!(thing.methods[0].parameters[0].names[2].as_deref(), Some("other"));
        assert_eq!(tree.class("d").and_then(|class| class.name(2)), None);
    }

    #[test]
    fn rejects_other_formats_and_duplicates() {
        assert!(parse_tiny_v2("v1\tofficial\tintermediary\n").is_err());
        assert!(parse_tiny_v2("tiny\t2\t0\ta\tb\nc\tx\ty\nc\tx\tz\n").is_err());
    }
}
