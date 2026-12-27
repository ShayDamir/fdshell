//! The `@E` escape expansion: the value's backslash sequences become bytes, the
//! `printf`-`%b`-family rule plus bash's own extensions, measured on bash
//! 5.3.20 — the named set (`\a\b\e\E\f\n\r\t\v\\`), `\c` + byte (the byte's low
//! five bits, `?` answering 0x7f; `\c` at the end stays literal), the numeric
//! runs of [`runs`], and unknown escapes keeping their backslash so the next
//! byte is processed as a literal. An escape that answers NUL truncates the
//! whole rest — bash's C string drops it — and the NUL is not in the result.

// mutants: --include-test fdshell --include-test transform

mod runs;

#[cfg(test)]
mod tests;

use alloc::vec::Vec;

use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;

use runs::{cp_run, hex_run, octal_run};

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
    // #[gamma::skip(try.propagate_to_unwrap, reason = "as_bytes fails only on corrupt length state, unreachable for API-built values", tag = "unreachable")]
    let bytes = value.as_bytes().change_context(ResolveError::Never)?;
    // #[gamma::skip(try.propagate_to_unwrap, reason = "expand never emits a NUL byte, so the rebuild from its bytes cannot fail", tag = "unreachable")]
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
        let (next, nul) = emit(bytes, i, &mut out, c);
        i = next;
        if nul {
            break;
        }
    }
    out
}

/// One escape at `i`: the bytes it answers and the index past it, plus whether
/// the answer was NUL (the walk truncates there). An unknown escape keeps the
/// backslash and advances one — the next byte is processed as a literal, the
/// `printf` precedent's shape.
fn emit(bytes: &[u8], i: usize, out: &mut Vec<u8>, c: u8) -> (usize, bool) {
    match c {
        b'a' => named(out, 0x07, i),
        b'b' => named(out, 0x08, i),
        b'e' | b'E' => named(out, 0x1b, i),
        b'f' => named(out, 0x0c, i),
        b'n' => named(out, 0x0a, i),
        b'r' => named(out, 0x0d, i),
        b't' => named(out, 0x09, i),
        b'v' => named(out, 0x0b, i),
        b'\\' => named(out, b'\\', i),
        b'c' => ctrl_c(bytes, i, out),
        b'x' => hex_run(bytes, i, out, 2),
        b'u' => cp_run(bytes, i, out, 4),
        b'U' => cp_run(bytes, i, out, 8),
        _ if octal_digit(c).is_some() => octal_run(bytes, i, out),
        _ => {
            out.push(b'\\');
            (i + 1, false)
        }
    }
}

fn named(out: &mut Vec<u8>, b: u8, i: usize) -> (usize, bool) {
    out.push(b);
    (i + 2, false)
}

/// `\c` + byte: the byte's low five bits, with `?` the measured exception
/// answering 0x7f; a zero answer truncates (the NUL is not in the result —
/// bash's C string truncates there), and `\c` at the end stays literal.
fn ctrl_c(bytes: &[u8], i: usize, out: &mut Vec<u8>) -> (usize, bool) {
    match bytes.get(i + 2).copied() {
        None => {
            out.extend_from_slice(b"\\c");
            (i + 2, false)
        }
        Some(b'?') => {
            out.push(0x7f);
            (i + 3, false)
        }
        Some(n) => {
            if n & 0x1f == 0 {
                // The index is dropped on the truncate — nothing follows.
                return (i, true);
            }
            out.push(n & 0x1f);
            (i + 3, false)
        }
    }
}

fn octal_digit(c: u8) -> Option<u8> {
    let d = c.checked_sub(b'0')?;
    (d <= 7).then_some(d)
}
