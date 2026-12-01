use crate::ClassFileError;

pub fn encode(text: &str) -> Vec<u8> {
    let mut output = Vec::with_capacity(text.len());
    for unit in text.encode_utf16() {
        match unit {
            0x0001..=0x007f => output.push(unit as u8),
            0x0000 | 0x0080..=0x07ff => {
                output.push(0xc0 | (unit >> 6) as u8);
                output.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                output.push(0xe0 | (unit >> 12) as u8);
                output.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                output.push(0x80 | (unit & 0x3f) as u8);
            }
        }
    }
    output
}

pub(crate) enum Decoded {
    Text(String),
    UnpairedSurrogate,
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Decoded, ClassFileError> {
    if bytes.iter().all(|&b| b != 0 && b < 0x80) {
        return Ok(Decoded::Text(bytes.iter().map(|&b| char::from(b)).collect()));
    }
    let mut units: Vec<u16> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let first = u16::from(bytes[index]);
        let (unit, width) = match first {
            0x01..=0x7f => (first, 1),
            0xc0..=0xdf => {
                let second = continuation(bytes, index + 1)?;
                (((first & 0x1f) << 6) | second, 2)
            }
            0xe0..=0xef => {
                let second = continuation(bytes, index + 1)?;
                let third = continuation(bytes, index + 2)?;
                (((first & 0x0f) << 12) | (second << 6) | third, 3)
            }
            _ => return Err(ClassFileError::InvalidModifiedUtf8),
        };
        units.push(unit);
        index += width;
    }
    Ok(String::from_utf16(&units).map_or(Decoded::UnpairedSurrogate, Decoded::Text))
}

fn continuation(bytes: &[u8], index: usize) -> Result<u16, ClassFileError> {
    match bytes.get(index) {
        Some(&b) if b & 0xc0 == 0x80 => Ok(u16::from(b & 0x3f)),
        _ => Err(ClassFileError::InvalidModifiedUtf8),
    }
}

#[cfg(test)]
mod tests {
    use super::Decoded;

    fn decode(bytes: &[u8]) -> Result<String, ()> {
        match super::decode(bytes) {
            Ok(Decoded::Text(text)) => Ok(text),
            _ => Err(()),
        }
    }

    #[test]
    fn decodes_ascii() {
        assert_eq!(decode(b"java/lang/Object").ok().as_deref(), Some("java/lang/Object"));
    }

    #[test]
    fn decodes_encoded_null_and_two_byte_sequences() {
        assert_eq!(decode(&[0xc0, 0x80, 0xc3, 0xa9]).ok().as_deref(), Some("\0é"));
    }

    #[test]
    fn decodes_surrogate_pairs() {
        let emoji = [0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80];
        assert_eq!(decode(&emoji).ok().as_deref(), Some("😀"));
    }

    #[test]
    fn flags_unpaired_surrogate() {
        assert!(matches!(super::decode(&[0xed, 0xa0, 0xbd]), Ok(Decoded::UnpairedSurrogate)));
    }

    #[test]
    fn encoding_round_trips() {
        for text in ["java/lang/Object", "\0é", "😀 mixed ✓"] {
            assert_eq!(decode(&super::encode(text)).ok().as_deref(), Some(text));
        }
    }

    #[test]
    fn rejects_raw_null() {
        assert!(decode(&[0x00]).is_err());
    }
}
