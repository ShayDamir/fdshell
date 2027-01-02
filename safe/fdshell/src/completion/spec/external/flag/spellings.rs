//! Flag spellings: one or two `|`-separated parts, each a short `-x`
//! or a long `--name`. The stored long keeps its `--` prefix, as the
//! seed table and the walk expect.

use alloc::vec::Vec;

pub(super) fn parse_spellings(text: &[u8]) -> Option<(Option<u8>, Option<&[u8]>)> {
    let parts: Vec<&[u8]> = text.split(|&byte| byte == b'|').collect();
    if parts.is_empty() || parts.len() > 2 {
        return None;
    }
    let mut short = None;
    let mut long = None;
    for part in parts {
        match (parse_short(part), parse_long(part)) {
            (Some(byte), None) if short.is_none() => short = Some(byte),
            (None, Some(name)) if long.is_none() => long = Some(name),
            _ => return None,
        }
    }
    Some((short, long))
}

fn parse_short(part: &[u8]) -> Option<u8> {
    let byte = part.get(1)?;
    if part.len() == 2
        && part.first() == Some(&b'-')
        && byte != &b'-'
        && *byte != b'='
        && !bad_byte(*byte)
    {
        Some(*byte)
    } else {
        None
    }
}

fn parse_long(part: &[u8]) -> Option<&[u8]> {
    let name = part.strip_prefix(b"--")?;
    if name.is_empty()
        || name
            .iter()
            .any(|&byte| bad_byte(byte) || matches!(byte, b'=' | b';' | b'|' | b':'))
    {
        return None;
    }
    Some(part)
}

fn bad_byte(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte < 0x20 || byte == 0x7f
}
