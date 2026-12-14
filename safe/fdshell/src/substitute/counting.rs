// mutants: -C --lib -C --test -C cmd_subst -- -E 'test(/^substitute::/) | binary(cmd_subst)'
//! The byte stream the substitution pass walks: a `Peekable` that counts only
//! what it hands out, so the loop's `idx` and the word's quote mask stay indexed
//! by the same position (`mask.rs` owns the output side).

use core::cell::Cell;

/// Counts the bytes it **hands out**; a peeked byte is counted only when it is
/// later handed out. `consumed` is therefore exactly the index of the next
/// unread byte, which is what the loop's `idx` and the word's quote mask are
/// indexed by. A plain `Peekable` counts a peeked byte at peek time, so every
/// helper that peeks ahead left `idx` one byte ahead of the mask (task #223:
/// the byte after a quoted expansion read its neighbour's mask bit).
/// The stream type is fixed to the word's bytes, so the helpers take a plain
/// `&mut Counting` instead of a `Peekable<impl Iterator>`.
pub(super) struct Counting<'a> {
    inner: core::iter::Copied<core::slice::Iter<'a, u8>>,
    consumed: Cell<usize>,
    peeked: Option<u8>,
}

impl<'a> Counting<'a> {
    /// A stream over one word's bytes, counting into `consumed`.
    pub(super) fn new(inner: core::iter::Copied<core::slice::Iter<'a, u8>>) -> Self {
        Self {
            inner,
            consumed: Cell::new(0),
            peeked: None,
        }
    }

    /// Bytes handed out so far: the index of the next unread byte.
    pub(super) fn consumed(&self) -> usize {
        self.consumed.get()
    }

    /// The next byte without consuming it; `None` is the end of the word.
    pub(super) fn peek(&mut self) -> Option<&u8> {
        if self.peeked.is_none() {
            self.peeked = self.inner.next();
        }
        self.peeked.as_ref()
    }
}

impl Iterator for Counting<'_> {
    type Item = u8;

    fn next(&mut self) -> Option<u8> {
        let item = self.peeked.take().or_else(|| self.inner.next());
        if item.is_some() {
            self.consumed.set(self.consumed.get() + 1);
        }
        item
    }
}
