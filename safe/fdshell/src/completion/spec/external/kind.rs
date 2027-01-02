//! Argument kinds for the external spec format, shared by `positional`
//! and a flag's `arg=`. A `values:` list is collected into the caller's
//! arena and referenced by index: a `&[&[u8]]` cannot borrow the input
//! directly, so `KindRef` names the arena slot and materialization
//! rebuilds the `ArgKind` slice on lookup.

use alloc::vec::Vec;

use super::super::kind::ArgKind;
use crate::completion::budget::MAX_SPEC_VALUES;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KindRef {
    Free,
    File,
    Values(usize),
}

impl KindRef {
    pub(super) fn materialize<'p, 'a>(&self, lists: &'p [Vec<&'a [u8]>]) -> ArgKind<'p>
    where
        'a: 'p,
    {
        match self {
            Self::Free => ArgKind::Free,
            Self::File => ArgKind::File,
            Self::Values(index) => lists
                .get(*index)
                .map_or(ArgKind::Free, |list| ArgKind::Values(list)),
        }
    }
}

/// Parse a `free` / `file` / `values:v1,v2,...` kind, appending a
/// `values:` list to `lists`. `None` rejects the enclosing block.
pub(super) fn parse_kind<'a>(text: &'a [u8], lists: &mut Vec<Vec<&'a [u8]>>) -> Option<KindRef> {
    match text {
        b"free" => Some(KindRef::Free),
        b"file" => Some(KindRef::File),
        _ => parse_values(text, lists),
    }
}

fn parse_values<'a>(text: &'a [u8], lists: &mut Vec<Vec<&'a [u8]>>) -> Option<KindRef> {
    let rest = text.strip_prefix(b"values:")?;
    if rest.is_empty() {
        return None;
    }
    let values: Vec<&'a [u8]> = rest.split(|&byte| byte == b',').collect();
    if values.len() > MAX_SPEC_VALUES || values.iter().any(|value| !valid_value(value)) {
        return None;
    }
    let index = lists.len();
    lists.push(values);
    Some(KindRef::Values(index))
}

/// A `values:` entry: non-empty, no whitespace, control, or delimiter
/// byte (`;`, `|`, `:`; `,` is the split itself).
fn valid_value(value: &[u8]) -> bool {
    !value.is_empty()
        && !value
            .iter()
            .any(|&byte| bad_byte(byte) || matches!(byte, b';' | b'|' | b':'))
}

/// A command name: non-empty, no leading `-`, no whitespace or control
/// byte, and no `=`, `;`, `|`, or `:`.
pub(super) fn valid_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.first() != Some(&b'-')
        && !name
            .iter()
            .any(|&byte| bad_byte(byte) || matches!(byte, b'=' | b';' | b'|' | b':'))
}

/// Whitespace or a control byte (including DEL).
fn bad_byte(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte < 0x20 || byte == 0x7f
}

#[cfg(test)]
mod tests;
