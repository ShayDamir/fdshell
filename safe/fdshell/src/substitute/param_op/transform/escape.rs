//! The `@E` escape expansion: the value's backslash sequences become bytes, the
//! `printf`-`%b`-family rule plus bash's own extensions, measured on bash
//! 5.3.20 — the named set (`\a\b\e\E\f\n\r\t\v\\`), `\c` + byte (the byte's low
//! five bits, `?` answering 0x7f; `\c` at the end stays literal), the numeric
//! runs of [`runs`], and unknown escapes keeping their backslash so the next
//! byte is processed as a literal. An escape that answers NUL truncates the
//! whole rest — bash's C string drops it — and the NUL is not in the result.

// mutants: --include-test fdshell --include-test transform

mod emit;
mod runs;

#[cfg(test)]
mod tests;

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

/// The expanded value through the nounset-checked lookup; an unset name pushes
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
    out.push(&ShortCStr::from_vec(expand(bytes)).change_context(ResolveError::Never)?);
    Ok(())
}

/// The expanded value: every backslash sequence answered, a NUL answer ending
/// the walk (the rest is dropped, as bash's C string truncates there).
pub(super) fn expand(bytes: &[u8]) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while let Some(&b) = bytes.get(i) {
        if b != b'\\' {
            out.push(b);
            i += 1;
            continue;
        }
        let Some(c) = bytes.get(i + 1).copied() else {
            out.push(b'\\');
            break;
        };
        let (next, nul) = emit::emit(bytes, i, &mut out, c);
        i = next;
        if nul {
            break;
        }
    }
    out
}
