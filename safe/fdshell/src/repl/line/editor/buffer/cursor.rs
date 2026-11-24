// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The cursor's own moves — one unit back and forward, the start and the end of the
//! line — and the word-rubout region the measured rows pin: back over trailing
//! whitespace, then the word, and stop at the whitespace before the word, which
//! stays. Every move stops at the ends of the line and does nothing there (measured:
//! Delete at the end of a line, Ctrl+K at the end of a line, Ctrl+U at the start of
//! one, and word-rubout with nothing before the cursor).

use super::Buffer;
use super::unit::Unit;

impl Buffer {
    pub(crate) fn forward(&mut self) {
        if self.cursor < self.units.len() {
            self.cursor += 1;
        }
    }

    pub(crate) fn backward(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    pub(crate) fn home(&mut self) {
        self.cursor = 0;
    }

    pub(crate) fn end(&mut self) {
        self.cursor = self.units.len();
    }

    /// The start of the word-rubout region: back over trailing whitespace, then
    /// the word, stopping at the whitespace before it — `None` when the cursor has
    /// nothing before it, which is the measured no-op.
    pub(crate) fn word_region(&self) -> Option<usize> {
        let mut start = self.cursor;
        while start > 0 && is_space(self.units.get(start - 1)?) {
            start -= 1;
        }
        while start > 0 && !is_space(self.units.get(start - 1)?) {
            start -= 1;
        }
        (start != self.cursor).then_some(start)
    }
}

/// A unit the word scan stops on: one of the three whitespace bytes (space, tab,
/// newline).
fn is_space(unit: &Unit) -> bool {
    matches!(unit.bytes(), b" " | b"\t" | b"\n")
}
