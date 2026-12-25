// mutants: -C --lib -C --test -C printf -- -E 'test(/^child::printf::/) | binary(printf)'

//! Shared field padding, sign split, and `core::fmt::Write` adapters for the
//! `printf` formatters.

use alloc::vec::Vec;
use core::fmt;

/// A `core::fmt::Write` over a `Vec<u8>`: float bodies render straight into
/// the final output buffer (or a scratch) instead of an intermediate
/// `String`.
pub(super) struct VecWriter<'a> {
    out: &'a mut Vec<u8>,
}

impl<'a> VecWriter<'a> {
    pub(super) fn new(out: &'a mut Vec<u8>) -> Self {
        Self { out }
    }
}

impl fmt::Write for VecWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.out.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

/// A `core::fmt::Write` over a fixed stack buffer, for bounded renderings
/// (the `%g` `%.17e` exponent probe).
pub(super) struct SliceWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> SliceWriter<'a> {
    pub(super) fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub(super) fn as_slice(&self) -> &[u8] {
        self.buf.get(..self.pos).unwrap_or(&[])
    }
}

impl fmt::Write for SliceWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.pos.saturating_add(s.len());
        let Some(slot) = self.buf.get_mut(self.pos..end) else {
            return Err(fmt::Error);
        };
        slot.copy_from_slice(s.as_bytes());
        self.pos = end;
        Ok(())
    }
}

/// A counting `core::fmt::Write`: measures a float body without keeping it,
/// so `pad` can size the field before the body is written for real.
/// Float formatting is a pure function of `(value, precision)`, so the
/// counting render and the writing render are byte-identical.
pub(super) struct CountWriter {
    n: usize,
}

impl CountWriter {
    pub(super) fn new() -> Self {
        Self { n: 0 }
    }

    pub(super) fn len(&self) -> usize {
        self.n
    }
}

impl fmt::Write for CountWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.n += s.len();
        Ok(())
    }
}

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
