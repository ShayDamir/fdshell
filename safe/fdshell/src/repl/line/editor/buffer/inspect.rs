// mutants: --include-test fdshell --include-test repl

//! The buffer's answers, kept apart from the operations that change them: the
//! display width, the first unit that differs from the state as displayed, the
//! width before an index, and the bytes of a tail or a region. The redraw asks
//! the first three — the width, the column to reprint from and the column an
//! index sits at — and the completion provider asks for the word's bytes; the
//! inserts and removals that move those answers live in the parent module, the
//! cursor's own moves in `cursor`.

use alloc::vec::Vec;

use super::Buffer;
use super::unit;

impl Buffer {
    /// The line's display width: kept in step with the stacks by the push and
    /// pop helpers, so the answer is the stored total.
    pub(crate) fn display_width(&self) -> usize {
        self.width
    }

    /// The first unit changed since the display was last remembered — the
    /// column the redraw starts reprinting from — or the end of the shorter of
    /// the buffer and the shown state when no edit happened (a move, then, is
    /// only a move).
    pub(crate) fn first_changed(&self, shown_len: usize) -> usize {
        self.dirty_from.unwrap_or_else(|| self.len().min(shown_len))
    }

    /// The display width of the units before `index`, without the prompt: the
    /// prefix widths the pushes keep, clamped to the line's end.
    pub(crate) fn width_before(&self, index: usize) -> usize {
        let index = index.min(self.len());
        // gamma-equivalent: relational.le_to_lt on `index <= self.left.len()` -> `(index) < (self.left.len())`; invariant: at index == left.len() both branches answer left_width(): the last left prefix, or left + right - right; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.le_to_lt, reason = "at index == left.len() both branches answer left_width(): the last left prefix, or left + right - right", tag = "equivalent")]
        if index <= self.left.len() {
            index
                .checked_sub(1)
                .and_then(|i| self.left_widths.get(i))
                .copied()
                .unwrap_or(0)
        } else {
            let steps = index - self.left.len();
            let total = self.right_width();
            let below = if steps >= self.right.len() {
                0
            } else {
                self.right_widths
                    .get(self.right.len() - steps - 1)
                    .copied()
                    // gamma-equivalent: literal.int_increment on `0` -> `1`; invariant: steps < right.len() and the prefix array tracks the stack, so the get always lands; re-derive when: the reason's invariant stops holding
                    // #[gamma::skip(literal.int_increment, reason = "steps < right.len() and the prefix array tracks the stack, so the get always lands", tag = "equivalent")]
                    .unwrap_or(0)
            };
            self.left_width() + total - below
        }
    }

    /// The bytes of the units from `index` on — the tail the redraw prints from
    /// the first changed column.
    pub(crate) fn bytes_from(&self, index: usize) -> Vec<u8> {
        // gamma-equivalent: relational.gt_to_ge on `index > self.len()` -> `(index) >= (self.len())`; invariant: index == len appends an empty range either way; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.gt_to_ge, reason = "index == len appends an empty range either way", tag = "equivalent")]
        if index > self.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.append_range(index, self.len(), &mut out);
        out
    }

    /// Append the bytes of the units from `index` on to `out` — the tail the
    /// redraw prints from the first changed column, without allocating one.
    pub(crate) fn append_bytes_from(&self, index: usize, out: &mut Vec<u8>) {
        // gamma-equivalent: relational.le_to_lt on `index <= self.len()` -> `(index) < (self.len())`; invariant: at index == len the range is empty either way; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.le_to_lt, reason = "at index == len the range is empty either way", tag = "equivalent")]
        if index <= self.len() {
            self.append_range(index, self.len(), out);
        }
    }

    /// The bytes of the units in `from..to` — the word the provider is asked about.
    pub(crate) fn bytes_in(&self, from: usize, to: usize) -> Vec<u8> {
        // gamma-equivalent: relational.gt_to_ge on `from > to` -> `(from) >= (to)`; invariant: from == to appends an empty range either way; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.gt_to_ge, reason = "from == to appends an empty range either way", tag = "equivalent")]
        if from > to {
            return Vec::new();
        }
        if to > self.len() {
            return Vec::new();
        }
        let mut out = Vec::new();
        self.append_range(from, to, &mut out);
        out
    }

    /// The line's bytes on the way out.
    pub(crate) fn bytes_out(&self) -> Vec<u8> {
        self.bytes_from(0)
    }

    fn append_range(&self, from: usize, to: usize, out: &mut Vec<u8>) {
        // gamma-equivalent: cond.always_true on `from < self.left.len()` -> `true`; invariant: from == left.len() takes an empty slice; from past it takes none; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(cond.always_true, reason = "from == left.len() takes an empty slice; from past it takes none", tag = "equivalent")]
        // gamma-equivalent: relational.lt_to_le on `from < self.left.len()` -> `(from) <= (self.left.len())`; invariant: from == left.len() takes an empty slice; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.lt_to_le, reason = "from == left.len() takes an empty slice", tag = "equivalent")]
        if from < self.left.len() {
            let end = to.min(self.left.len());
            if let Some(slice) = self.left.get(from..end) {
                unit::append_bytes(slice, out);
            }
        }
        // gamma-equivalent: relational.gt_to_ge on `to > self.left.len()` -> `(to) >= (self.left.len())`; invariant: to == left.len() takes zero units either way; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.gt_to_ge, reason = "to == left.len() takes zero units either way", tag = "equivalent")]
        if to > self.left.len() {
            let start = from.max(self.left.len());
            for unit in self
                .right
                .iter()
                .rev()
                .skip(start - self.left.len())
                .take(to - start)
            {
                out.extend_from_slice(unit.bytes());
            }
        }
    }
}
