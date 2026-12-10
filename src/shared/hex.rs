//! Small shared byte helpers.

/// Decodes an even-length hexadecimal string into bytes.
pub(crate) fn decode_hex(value: &str) -> Result<Vec<u8>, String> {
    if !value.len().is_multiple_of(2) {
        return Err("invalid_hex: expected an even number of digits".into());
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let digit = |byte: u8| match byte {
                b'0'..=b'9' => Ok(byte - b'0'),
                b'a'..=b'f' => Ok(byte - b'a' + 10),
                b'A'..=b'F' => Ok(byte - b'A' + 10),
                _ => Err("invalid_hex: contains a non-hex digit".to_string()),
            };
            Ok((digit(pair[0])? << 4) | digit(pair[1])?)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_pairs() {
        assert_eq!(decode_hex("00ff10").unwrap(), vec![0x00, 0xff, 0x10]);
    }

    #[test]
    fn rejects_odd_length_and_non_hex() {
        assert!(decode_hex("abc").unwrap_err().starts_with("invalid_hex"));
        assert!(decode_hex("zz").unwrap_err().starts_with("invalid_hex"));
    }
}
