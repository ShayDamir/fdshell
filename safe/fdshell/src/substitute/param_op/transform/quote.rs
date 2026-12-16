//! The `@Q`/`@K`/`@k` quoting: the value always comes back quoted — `'…'` when
//! every byte is printable, `$'…'` when any byte needs an escape. The escape
//! set is bash 5.3.20's measured one: `\a \b \t \n \v \f \r \E`, `\\`, `\'`,
//! else 3-digit octal; an embedded `'` is `'\''` inside the `'…'` form and `\'`
//! inside the `$'…'` form. The byte rules live in [`utf8`].

// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

mod utf8;

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

use utf8::{control, octal, printable, utf8_at};

/// The quoted value through the nounset-checked lookup; an unset name pushes
/// nothing, `set -u` bails inside the lookup (the case arm's shape).
pub(super) fn push(
    state: &ShellState,
    name: &ShortCStr,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    let Some(value) = state.param_value(name)? else {
        return Ok(());
    };
    let bytes = value.as_bytes().change_context(ResolveError::Never)?;
    out.push(&ShortCStr::from_vec(quote(bytes)).change_context(ResolveError::Never)?);
    Ok(())
}

/// The quoted form, shared with the `@A` assignment's value: one walk decides
/// the wrapper, the next builds the body under it, so the two rules cannot
/// drift. A printable UTF-8 sequence is consumed whole, so its continuation
/// bytes never read as stray ones.
pub(super) fn quote(bytes: &[u8]) -> Vec<u8> {
    let needs = needs_escape(bytes);
    let mut out = Vec::with_capacity(bytes.len() + 4);
    if needs {
        out.extend_from_slice(b"$'");
    } else {
        out.push(b'\'');
    }
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b >= 0x80 {
            match utf8_at(bytes, i) {
                Some((len, cp)) if printable(cp) => {
                    if let Some(seq) = bytes.get(i..i + len) {
                        out.extend_from_slice(seq);
                    }
                    i += len;
                    continue;
                }
                _ => {}
            }
            octal(&mut out, b);
            i += 1;
            continue;
        }
        if needs {
            match b {
                b'\\' => out.extend_from_slice(b"\\\\"),
                b'\'' => out.extend_from_slice(b"\\'"),
                _ if b < 0x20 || b == 0x7f => control(&mut out, b),
                _ => out.push(b),
            }
        } else if b == b'\'' {
            out.extend_from_slice(b"'\\''");
        } else {
            out.push(b);
        }
        i += 1;
    }
    out.push(b'\'');
    out
}

/// Whether any byte needs an escape: a control byte, or a high byte that is not
/// a printable UTF-8 sequence.
fn needs_escape(bytes: &[u8]) -> bool {
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b >= 0x80 {
            let step = match utf8_at(bytes, i) {
                Some((len, cp)) if printable(cp) => len,
                _ => 1,
            };
            if step == 1 {
                return true;
            }
            i += step;
            continue;
        }
        if b < 0x20 || b == 0x7f {
            return true;
        }
        i += 1;
    }
    false
}
