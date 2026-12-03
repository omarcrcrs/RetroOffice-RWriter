//! Base64: bytes written with 64 printable characters, four for every
//! three bytes. It is how a `.fodt` file, which is all text, carries its
//! pictures.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Writes bytes as base64, with `=` at the end to fill the last group.
pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        // Three bytes side by side are four numbers of six bits.
        let first = u32::from(group[0]);
        let second = u32::from(group.get(1).copied().unwrap_or(0));
        let third = u32::from(group.get(2).copied().unwrap_or(0));
        let all = (first << 16) | (second << 8) | third;
        let letter = |shift: u32| char::from(ALPHABET[((all >> shift) & 63) as usize]);
        text.push(letter(18));
        text.push(letter(12));
        text.push(if group.len() > 1 { letter(6) } else { '=' });
        text.push(if group.len() > 2 { letter(0) } else { '=' });
    }
    text
}

/// Reads base64 back into bytes. Spaces and line breaks between the
/// characters are passed over, as files have them. `None` if anything else
/// is in the way, or if the text stops in the middle of a byte.
pub(crate) fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    // The bits read and not yet made into a byte, and how many they are.
    let (mut bits, mut count) = (0u32, 0u32);
    let mut ended = false;
    for character in text.bytes() {
        let value = match character {
            b' ' | b'\t' | b'\n' | b'\r' => continue,
            b'=' => {
                ended = true;
                continue;
            }
            // Nothing but filling comes after the filling.
            _ if ended => return None,
            b'A'..=b'Z' => character - b'A',
            b'a'..=b'z' => character - b'a' + 26,
            b'0'..=b'9' => character - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            // In range: the eight bits on top of the `count` left over.
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    // A lone character at the end is not even one byte.
    (count < 6).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_written_four_characters_for_every_three() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"M"), "TQ==");
        assert_eq!(encode(b"Ma"), "TWE=");
        assert_eq!(encode(b"Man"), "TWFu");
        assert_eq!(encode(b"hola, mundo"), "aG9sYSwgbXVuZG8=");
        assert_eq!(encode(&[0xFB, 0xFF, 0xBE]), "+/++");
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let all: Vec<u8> = (0..=255).collect();
        for length in [0, 1, 2, 3, 4, 5, 255, 256] {
            let bytes = &all[..length];
            assert_eq!(decode(&encode(bytes)).as_deref(), Some(bytes));
        }
        // As files have it: in lines, and sometimes with no filling.
        assert_eq!(
            decode("aG9s\n  YSwg\r\nbXVu ZG8=\n").as_deref(),
            Some(&b"hola, mundo"[..])
        );
        assert_eq!(decode("TQ").as_deref(), Some(&b"M"[..]));
    }

    #[test]
    fn what_is_not_base64_is_refused() {
        assert_eq!(decode("TW*u"), None);
        assert_eq!(decode("TQ==TQ=="), None);
        assert_eq!(decode("T"), None);
        assert_eq!(decode("TWFuT"), None);
    }
}
