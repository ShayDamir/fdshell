// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

//! One escape of the `@E` expansion: the bytes it answers and the index past
//! it, plus whether the answer was NUL (the walk truncates there). An unknown
//! escape keeps the backslash and advances one — the next byte is processed as
//! a literal, the `printf` precedent's shape.

use alloc::vec::Vec;

use super::runs::{cp_run, hex_run, octal_run};

/// One escape at `i`: the bytes it answers and the index past it, plus whether
/// the answer was NUL (the walk truncates there). An unknown escape keeps the
/// backslash and advances one — the next byte is processed as a literal, the
/// `printf` precedent's shape.
pub(super) fn emit(bytes: &[u8], i: usize, out: &mut Vec<u8>, c: u8) -> (usize, bool) {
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
            let v = n & 0x1f;
            if v == 0 {
                // The index is dropped on the truncate — nothing follows.
                return (i, true);
            }
            out.push(v);
            (i + 3, false)
        }
    }
}

fn octal_digit(c: u8) -> Option<u8> {
    let d = c.checked_sub(b'0')?;
    (d <= 7).then_some(d)
}
