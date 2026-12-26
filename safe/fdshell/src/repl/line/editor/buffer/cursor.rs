// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The cursor's own moves — one unit back and forward, the start and the end of the
//! line — and the word-rubout region the measured rows pin: back over trailing
//! whitespace, then the word, and stop at the whitespace before the word, which
//! stays. Every move stops at the ends of the line and does nothing there (measured:
//! Delete at the end of a line, Ctrl+K at the end of a line, Ctrl+U at the start of
//! one, and word-rubout with nothing before the cursor). A move pushes one unit
//! between the two stacks; it changes no unit, so it sets no dirty hint.

use alloc::vec::Vec;

use super::Buffer;
use super::unit::Unit;

impl Buffer {
    pub(crate) fn forward(&mut self) {
        if let Some(unit) = self.pop_right() {
            self.push_left(unit);
        }
    }

    pub(crate) fn backward(&mut self) {
        if let Some(unit) = self.pop_left() {
            self.push_right(unit);
        }
    }

    pub(crate) fn home(&mut self) {
        while let Some(unit) = self.pop_left() {
            self.push_right(unit);
        }
    }

    pub(crate) fn end(&mut self) {
        while let Some(unit) = self.pop_right() {
            self.push_left(unit);
        }
    }

    /// The start of the word-rubout region: back over trailing whitespace, then
    /// the word, stopping at the whitespace before it — `None` when the cursor has
    /// nothing before it, which is the measured no-op.
    pub(crate) fn word_region(&self) -> Option<usize> {
        let mut start = self.cursor();
        while start > 0 && is_space(self.left.get(start - 1)?) {
            start -= 1;
        }
        while start > 0 && !is_space(self.left.get(start - 1)?) {
            start -= 1;
        }
        (start != self.cursor()).then_some(start)
    }

    /// The word under the cursor as the completion's break rule sees it: its start (a
    /// unit index, which is also the start of the region the insert replaces) and its
    /// bytes — the two the provider's signature asks for. The cursor ends the word, so
    /// what sits behind it stays out of it.
    pub(crate) fn word_at(&self, is_break: impl Fn(&[u8]) -> bool) -> (usize, Vec<u8>) {
        let mut start = self.cursor();
        while start > 0 {
            let Some(unit) = self.left.get(start - 1) else {
                break;
            };
            if is_break(unit.bytes()) {
                break;
            }
            start -= 1;
        }
        (start, self.bytes_in(start, self.cursor()))
    }
}

/// A unit the word scan stops on: one of the three whitespace bytes (space, tab,
/// newline).
fn is_space(unit: &Unit) -> bool {
    matches!(unit.bytes(), b" " | b"\t" | b"\n")
}
