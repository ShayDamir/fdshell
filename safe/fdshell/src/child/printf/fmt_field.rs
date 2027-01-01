// mutants: --include-test fdshell --include-test printf

//! Shared field padding, sign split, and `core::fmt::Write` adapters for the
//! `printf` formatters.

use alloc::vec::Vec;

mod writers;

pub(super) use writers::{CountWriter, SliceWriter, VecWriter};

/// Pad `prefix` + body to `width` bytes and append to `out`. `core_len` is
/// the body's length, known before it is written; `write_body` renders the
/// body into `out` at the position `pad` places it.
///
/// `left` left-justifies (space-fill on the right). `zero` zero-fills the
/// body only — never the `prefix` (the sign) — when right-justified;
/// otherwise spaces fill. A `width` at most the combined length prints the
/// field unchanged.
pub(super) fn pad(
    left: bool,
    zero: bool,
    width: usize,
    prefix: &[u8],
    core_len: usize,
    write_body: impl FnOnce(&mut Vec<u8>),
    out: &mut Vec<u8>,
) {
    let fill = width.saturating_sub(prefix.len() + core_len);
    if left {
        out.extend_from_slice(prefix);
        write_body(out);
        for _ in 0..fill {
            out.push(b' ');
        }
        return;
    }
    if zero {
        out.extend_from_slice(prefix);
        for _ in 0..fill {
            out.push(b'0');
        }
        write_body(out);
    } else {
        for _ in 0..fill {
            out.push(b' ');
        }
        out.extend_from_slice(prefix);
        write_body(out);
    }
}
