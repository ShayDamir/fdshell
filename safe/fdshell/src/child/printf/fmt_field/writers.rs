// mutants: --include-test fdshell --include-test printf

use alloc::vec::Vec;
use core::fmt;

/// A `core::fmt::Write` over a `Vec<u8>`: float bodies render straight into
/// the final output buffer (or a scratch) instead of an intermediate
/// `String`.
pub(crate) struct VecWriter<'a> {
    out: &'a mut Vec<u8>,
}

impl<'a> VecWriter<'a> {
    pub(crate) fn new(out: &'a mut Vec<u8>) -> Self {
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
pub(crate) struct SliceWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> SliceWriter<'a> {
    pub(crate) fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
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
pub(crate) struct CountWriter {
    n: usize,
}

impl CountWriter {
    pub(crate) fn new() -> Self {
        Self { n: 0 }
    }

    pub(crate) fn len(&self) -> usize {
        self.n
    }
}

impl fmt::Write for CountWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.n += s.len();
        Ok(())
    }
}
