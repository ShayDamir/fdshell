// mutants: --include-test fdshell --include-test brace_expand
//! Rendering one element of a sequence: bash's `itos` plus ST_ZINT zero-padding.

use alloc::vec;
use alloc::vec::Vec;

use crate::brace_expand::seq::{SeqKind, SeqSpec};

impl SeqSpec {
    /// Render one element (bash's `itos` plus ST_ZINT zero-padding).
    pub(super) fn render(&self, n: i64) -> Vec<u8> {
        match self.kind {
            SeqKind::Char => vec![n as u8],
            SeqKind::Int => decimal_bytes(n),
            SeqKind::ZInt => render_zint(n, self.width),
        }
    }
}

/// Decimal bytes of `n` (sign included), written from a stack scratch in
/// reverse with `unsigned_abs`, so `i64::MIN` needs no negation. One
/// allocation: the returned word `mkseq` needs anyway.
fn decimal_bytes(n: i64) -> Vec<u8> {
    let mut scratch = [0u8; 20];
    let mut end = scratch.len();
    let mut mag = n.unsigned_abs();
    loop {
        let digit = b'0' + u8::try_from(mag % 10).unwrap_or(0);
        end -= 1;
        if let Some(slot) = scratch.get_mut(end) {
            *slot = digit;
        }
        mag /= 10;
        if mag == 0 {
            break;
        }
    }
    if n < 0 {
        end -= 1;
        if let Some(slot) = scratch.get_mut(end) {
            *slot = b'-';
        }
    }
    let Some(bytes) = scratch.get(end..) else {
        return Vec::new();
    };
    Vec::from(bytes)
}

/// Zero-padded integer (bash's ST_ZINT): pad with `0` to `width`, keeping a
/// leading `-` for negatives.
fn render_zint(n: i64, width: usize) -> Vec<u8> {
    let digits = decimal_bytes(n);
    if digits.len() >= width {
        return digits;
    }
    let mut out: Vec<u8> = Vec::with_capacity(width);
    let magnitude = if n < 0 {
        match digits.split_first() {
            Some((_, rest)) => {
                out.push(b'-');
                rest
            }
            None => digits.as_slice(),
        }
    } else {
        digits.as_slice()
    };
    out.extend(core::iter::repeat_n(
        b'0',
        width - out.len() - magnitude.len(),
    ));
    out.extend_from_slice(magnitude);
    out
}
