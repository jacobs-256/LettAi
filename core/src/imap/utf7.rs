//! IMAP's modified UTF-7 for mailbox names (RFC 3501 §5.1.3).
//!
//! Printable ASCII stands for itself, `&-` is a literal `&`, and other text is
//! UTF-16BE in base64 using `,` instead of `/`, between `&` and `-`.

/// Encodes a display name as modified UTF-7 for a CREATE command.
pub(crate) fn encode(name: &str) -> String {
    let mut output = String::with_capacity(name.len());
    let mut shifted = Vec::new();
    for character in name.chars() {
        if character == '&' {
            flush_shifted(&mut shifted, &mut output);
            output.push_str("&-");
        } else if is_direct(character) {
            flush_shifted(&mut shifted, &mut output);
            output.push(character);
        } else {
            let mut units = [0u16; 2];
            shifted.extend_from_slice(character.encode_utf16(&mut units));
        }
    }
    flush_shifted(&mut shifted, &mut output);
    output
}

fn is_direct(character: char) -> bool {
    character.is_ascii() && (0x20..=0x7e).contains(&(character as u32)) && character != '&'
}

fn flush_shifted(shifted: &mut Vec<u16>, output: &mut String) {
    if shifted.is_empty() {
        return;
    }
    output.push('&');
    output.push_str(&encode_shifted(shifted));
    output.push('-');
    shifted.clear();
}

fn encode_shifted(units: &[u16]) -> String {
    let mut buffer = 0u32;
    let mut bits = 0u32;
    let mut encoded = String::new();
    for unit in units {
        let pending = if bits == 0 {
            0
        } else {
            buffer & ((1 << bits) - 1)
        };
        buffer = (pending << 16) | u32::from(*unit);
        bits += 16;
        while bits >= 6 {
            bits -= 6;
            encoded.push(alphabet(((buffer >> bits) & 0x3f) as u8));
        }
    }
    if bits > 0 {
        let remainder = buffer & ((1 << bits) - 1);
        encoded.push(alphabet((remainder << (6 - bits)) as u8));
    }
    encoded
}

fn alphabet(sextet: u8) -> char {
    match sextet {
        0..=25 => char::from(b'A' + sextet),
        26..=51 => char::from(b'a' + sextet - 26),
        52..=61 => char::from(b'0' + sextet - 52),
        62 => '+',
        _ => ',',
    }
}

/// Decodes a mailbox name; `None` when the name is not valid modified UTF-7,
/// so callers can fall back to the raw name instead of showing garbage.
pub(crate) fn decode(name: &str) -> Option<String> {
    let mut output = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        output.push_str(&rest[..start]);
        let shifted = &rest[start + 1..];
        let end = shifted.find('-')?;
        if end == 0 {
            output.push('&');
        } else {
            output.push_str(&decode_shifted(&shifted[..end])?);
        }
        rest = &shifted[end + 1..];
    }
    output.push_str(rest);
    Some(output)
}

fn decode_shifted(encoded: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(encoded.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for character in encoded.bytes() {
        buffer = (buffer << 6) | u32::from(sextet(character)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((buffer >> bits) as u8);
        }
    }
    // Leftover bits are padding and must be zero.
    if buffer & ((1 << bits) - 1) != 0 || bytes.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).ok()
}

fn sextet(character: u8) -> Option<u8> {
    match character {
        b'A'..=b'Z' => Some(character - b'A'),
        b'a'..=b'z' => Some(character - b'a' + 26),
        b'0'..=b'9' => Some(character - b'0' + 52),
        b'+' => Some(62),
        b',' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, encode};

    #[test]
    fn decodes_names_used_by_real_servers() {
        assert_eq!(decode("INBOX").as_deref(), Some("INBOX"));
        assert_eq!(decode("&XfJT0ZAB-").as_deref(), Some("已发送"));
        assert_eq!(decode("&g0l6P3ux-").as_deref(), Some("草稿箱"));
        assert_eq!(decode("&XfJSIJZk-").as_deref(), Some("已删除"));
        assert_eq!(decode("&V4NXPpCuTvY-").as_deref(), Some("垃圾邮件"));
        assert_eq!(
            decode("[Gmail]/&V4NXPpCuTvY-").as_deref(),
            Some("[Gmail]/垃圾邮件")
        );
        assert_eq!(
            decode("Projects/&ZeVnLIqe-").as_deref(),
            Some("Projects/日本語")
        );
    }

    #[test]
    fn handles_literal_ampersands_and_surrogate_pairs() {
        assert_eq!(decode("Tom &- Jerry").as_deref(), Some("Tom & Jerry"));
        assert_eq!(decode("&2D3eAA-").as_deref(), Some("😀"));
    }

    #[test]
    fn encodes_the_names_servers_list_back() {
        for (plain, encoded) in [
            ("INBOX", "INBOX"),
            ("已发送", "&XfJT0ZAB-"),
            ("草稿箱", "&g0l6P3ux-"),
            ("已删除", "&XfJSIJZk-"),
            ("垃圾邮件", "&V4NXPpCuTvY-"),
            ("日本語", "&ZeVnLIqe-"),
            ("Tom & Jerry", "Tom &- Jerry"),
            ("😀", "&2D3eAA-"),
        ] {
            assert_eq!(encode(plain), encoded);
            assert_eq!(decode(encoded).as_deref(), Some(plain));
        }
    }

    #[test]
    fn rejects_malformed_names() {
        assert_eq!(decode("&XfJT0ZAB"), None, "unterminated shift");
        assert_eq!(decode("&Xf!-"), None, "character outside the alphabet");
        assert_eq!(decode("&2D0-"), None, "unpaired surrogate");
        assert_eq!(decode("&AB-"), None, "odd byte count");
    }
}
