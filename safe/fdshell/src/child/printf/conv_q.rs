// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! `%q`: shell-quoting of an argument — the shortest form that re-reads as the
//! same word: unquoted, backslash-escaped, or the `$'…'` form. The UTF-8 unit
//! the rules are written over is decoded in `decode`.

mod decode;
mod dollar;

use alloc::vec::Vec;
pub(super) use decode::Unit;
use decode::decode;

/// Shell-quote `bytes` (already precision-truncated) for re-use as one word.
pub(super) fn render(bytes: &[u8]) -> Vec<u8> {
    if bytes.is_empty() {
        return b"''".to_vec();
    }
    match classify(bytes) {
        Style::Unquoted => bytes.to_vec(),
        Style::Escaped => escape_form(&decode(bytes)),
        Style::Dollar => dollar::dollar_form(&decode(bytes)),
    }
}

/// The quoting form chosen for the whole argument.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(test, derive(Debug))]
enum Style {
    Unquoted,
    Escaped,
    Dollar,
}

/// The quoting form the bytes need, without building the decoded units:
/// an invalid byte forces `$'…'`, a control char or DEL forces `$'…'`, and
/// any escapable char forces backslash-escaping. This is the one owner of
/// the quoting decision: `render` trusts it, decoding only for the forms
/// that need the units.
fn classify(bytes: &[u8]) -> Style {
    let mut s = Style::Unquoted;
    let mut i = 0;
    while i < bytes.len() {
        let Some(c) = core::str::from_utf8(bytes.get(i..).unwrap_or(&[]))
            .ok()
            .and_then(|text| text.chars().next())
        else {
            return Style::Dollar;
        };
        if c.is_control() || c as u32 == 0x7f {
            return Style::Dollar;
        }
        if needs_escape(c, i == 0) {
            s = Style::Escaped;
        }
        i += c.len_utf8();
    }
    s
}

/// A character that is not safe to leave bare (so it needs a backslash, or the
/// argument needs the `$'…'` form). `#`/`~` are unsafe only at the start.
fn needs_escape(c: char, at_start: bool) -> bool {
    if c.is_ascii_alphanumeric() {
        return false;
    }
    if matches!(c, '_' | '-' | '.' | ':' | '/' | '@' | '=' | '%' | '+') {
        return false;
    }
    if matches!(c, '#' | '~') {
        return at_start;
    }
    c.is_ascii()
}

/// Backslash-escape the non-safe characters, leaving the rest (including valid
/// multi-byte UTF-8) raw.
fn escape_form(units: &[Unit]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, u) in units.iter().enumerate() {
        let Unit::Char(c) = u else {
            continue;
        };
        if needs_escape(*c, i == 0) {
            out.push(b'\\');
        }
        out.extend_from_slice(c.encode_utf8(&mut [0u8; 4]).as_bytes());
    }
    out
}
