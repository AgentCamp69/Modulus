use std::borrow::Cow;

pub fn remap_descriptor<'a, 'm, F>(descriptor: &'a str, map_class: F) -> Cow<'a, str>
where
    F: Fn(&str) -> Option<&'m str>,
{
    if !descriptor.contains('L') {
        return Cow::Borrowed(descriptor);
    }
    let mut output = String::with_capacity(descriptor.len() + 16);
    let mut changed = false;
    let mut rest = descriptor;
    while let Some(start) = rest.find('L') {
        output.push_str(&rest[..=start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find(';') else {
            output.push_str(after);
            rest = "";
            break;
        };
        let name = &after[..end];
        match map_class(name) {
            Some(mapped) if mapped != name => {
                output.push_str(mapped);
                changed = true;
            }
            _ => output.push_str(name),
        }
        output.push(';');
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    if changed { Cow::Owned(output) } else { Cow::Borrowed(descriptor) }
}

pub fn remap_signature<'a, 'm, F>(signature: &'a str, map_class: F) -> Cow<'a, str>
where
    F: Fn(&str) -> Option<&'m str>,
{
    remap_signature_with(signature, &map_class)
}

type ClassMapper<'f, 'm> = &'f dyn Fn(&str) -> Option<&'m str>;

fn remap_signature_with<'a>(signature: &'a str, map_class: ClassMapper<'_, '_>) -> Cow<'a, str> {
    if !signature.contains('L') {
        return Cow::Borrowed(signature);
    }
    let bytes = signature.as_bytes();
    let mut output = String::with_capacity(signature.len() + 16);
    let mut changed = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'L' && starts_class_type(bytes, index) {
            index = remap_class_type(signature, index, map_class, &mut output, &mut changed);
        } else {
            output.push(char::from(byte));
            index += 1;
        }
    }
    if changed { Cow::Owned(output) } else { Cow::Borrowed(signature) }
}

fn starts_class_type(bytes: &[u8], index: usize) -> bool {
    match index.checked_sub(1).map(|previous| bytes[previous]) {
        None => true,
        Some(previous) => matches!(previous, b'(' | b')' | b'[' | b';' | b'<' | b'>' | b':' | b'^' | b'+' | b'-')
            || previous.is_ascii_uppercase() && is_base_type_run(bytes, index),
    }
}

fn is_base_type_run(bytes: &[u8], index: usize) -> bool {
    let mut cursor = index;
    while cursor > 0 && matches!(bytes[cursor - 1], b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' | b'V') {
        cursor -= 1;
    }
    cursor == 0 || matches!(bytes[cursor - 1], b'(' | b')' | b'[' | b';' | b'<' | b'>' | b':' | b'^')
}

fn remap_class_type(signature: &str, start: usize, map_class: ClassMapper<'_, '_>, output: &mut String, changed: &mut bool) -> usize {
    let bytes = signature.as_bytes();
    output.push('L');
    let mut index = start + 1;
    let mut outer: Option<String> = None;
    loop {
        let name_start = index;
        while index < bytes.len() && !matches!(bytes[index], b'<' | b';' | b'.') {
            index += 1;
        }
        let simple = &signature[name_start..index];
        let original = match &outer {
            None => simple.to_owned(),
            Some(outer_name) => format!("{outer_name}${simple}"),
        };
        let written = match (&outer, map_class(&original)) {
            (None, Some(mapped)) => mapped.to_owned(),
            (None, None) => original.clone(),
            (Some(_), Some(mapped)) => mapped.rsplit_once('$').map_or(mapped, |(_, inner)| inner).to_owned(),
            (Some(_), None) => simple.to_owned(),
        };
        if written != simple {
            *changed = true;
        }
        output.push_str(&written);
        outer = Some(original);
        if index < bytes.len() && bytes[index] == b'<' {
            let close = matching_angle(bytes, index);
            let arguments = &signature[index..=close];
            let remapped = remap_signature_with(arguments, map_class);
            if let Cow::Owned(_) = remapped {
                *changed = true;
            }
            output.push_str(&remapped);
            index = close + 1;
        }
        match bytes.get(index) {
            Some(b'.') => {
                output.push('.');
                index += 1;
            }
            Some(b';') => {
                output.push(';');
                return index + 1;
            }
            _ => return index,
        }
    }
}

fn matching_angle(bytes: &[u8], open: usize) -> usize {
    let mut depth = 0;
    for (offset, &byte) in bytes[open..].iter().enumerate() {
        match byte {
            b'<' => depth += 1,
            b'>' => {
                depth -= 1;
                if depth == 0 {
                    return open + offset;
                }
            }
            _ => {}
        }
    }
    bytes.len() - 1
}

pub fn java_type_to_descriptor(java_type: &str, map_class: impl Fn(&str) -> String) -> String {
    let dimensions = java_type.matches("[]").count();
    let base = java_type.trim_end_matches("[]");
    let mut descriptor = "[".repeat(dimensions);
    match base {
        "byte" => descriptor.push('B'),
        "char" => descriptor.push('C'),
        "double" => descriptor.push('D'),
        "float" => descriptor.push('F'),
        "int" => descriptor.push('I'),
        "long" => descriptor.push('J'),
        "short" => descriptor.push('S'),
        "boolean" => descriptor.push('Z'),
        "void" => descriptor.push('V'),
        class => {
            descriptor.push('L');
            descriptor.push_str(&map_class(&class.replace('.', "/")));
            descriptor.push(';');
        }
    }
    descriptor
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapper(name: &str) -> Option<&'static str> {
        match name {
            "a" => Some("net/minecraft/Outer"),
            "a$b" => Some("net/minecraft/Outer$Inner"),
            "c" => Some("net/minecraft/Thing"),
            "La" => Some("wrong"),
            _ => None,
        }
    }

    #[test]
    fn remaps_method_descriptors() {
        assert_eq!(remap_descriptor("(La;I[Lc;Ljava/lang/String;)La$b;", mapper),
            "(Lnet/minecraft/Outer;I[Lnet/minecraft/Thing;Ljava/lang/String;)Lnet/minecraft/Outer$Inner;");
        assert!(matches!(remap_descriptor("(IJ)V", mapper), Cow::Borrowed(_)));
        assert_eq!(remap_descriptor("(ZLa;)V", mapper), "(ZLnet/minecraft/Outer;)V");
    }

    #[test]
    fn remaps_generic_signatures() {
        assert_eq!(
            remap_signature("<T:La;>Ljava/util/List<+Lc;>;Ljava/lang/Comparable<TT;>;", mapper),
            "<T:Lnet/minecraft/Outer;>Ljava/util/List<+Lnet/minecraft/Thing;>;Ljava/lang/Comparable<TT;>;"
        );
        assert_eq!(remap_signature("La<Lc;>.b<TT;>;", mapper), "Lnet/minecraft/Outer<Lnet/minecraft/Thing;>.Inner<TT;>;");
        assert_eq!(remap_signature("(TLa;[[Lc;)TLa;", mapper), "(TLa;[[Lnet/minecraft/Thing;)TLa;");
        assert_eq!(remap_signature("(ILa;)V", mapper), "(ILnet/minecraft/Outer;)V");
    }

    #[test]
    fn converts_java_types() {
        let identity = |name: &str| name.to_owned();
        assert_eq!(java_type_to_descriptor("int[][]", identity), "[[I");
        assert_eq!(java_type_to_descriptor("net.minecraft.Foo$Bar[]", identity), "[Lnet/minecraft/Foo$Bar;");
    }
}
