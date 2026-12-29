// mutants: --include-test fdshell --include-test repl

//! The two stacks the buffer is: `left` in order, `right` reversed, each with
//! the prefix widths of the units it holds. The right prefixes accumulate
//! from the bottom of the stack — the end of the line — so a push appends one
//! entry; [`Buffer::width_before`] takes a top prefix as the total minus
//! the bottom prefix below it. Every mutation goes through the push and pop
//! helpers here — they alone keep the prefix widths and the total `width` in
//! step with the stacks, so no other code touches them.

use crate::repl::prompt::width::unit_width;

use super::{Buffer, Unit};

impl Buffer {
    pub(crate) fn push_left(&mut self, unit: Unit) {
        let width = unit_width(unit.bytes());
        self.width += width;
        let prefix = self.left_width() + width;
        self.left_widths.push(prefix);
        self.left.push(unit);
    }

    pub(crate) fn pop_left(&mut self) -> Option<Unit> {
        let unit = self.left.pop()?;
        self.width -= unit_width(unit.bytes());
        self.left_widths.pop();
        Some(unit)
    }

    pub(crate) fn push_right(&mut self, unit: Unit) {
        let width = unit_width(unit.bytes());
        self.width += width;
        let prefix = self.right_width() + width;
        self.right_widths.push(prefix);
        self.right.push(unit);
    }

    pub(crate) fn pop_right(&mut self) -> Option<Unit> {
        let unit = self.right.pop()?;
        self.width -= unit_width(unit.bytes());
        self.right_widths.pop();
        Some(unit)
    }

    pub(crate) fn left_width(&self) -> usize {
        self.left_widths.last().copied().unwrap_or(0)
    }

    pub(crate) fn right_width(&self) -> usize {
        self.right_widths.last().copied().unwrap_or(0)
    }

    /// Move the cursor to `index`, pushing and popping between the stacks.
    /// An index past an end stops at that end.
    pub(crate) fn move_to(&mut self, index: usize) {
        // gamma-equivalent: relational.lt_to_le on `self.left.len() < index` -> `(self.left.len()) <= (index)`; invariant: at left.len() == index the first loop moves one unit and the second moves it back; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(relational.lt_to_le, reason = "at left.len() == index the first loop moves one unit and the second moves it back", tag = "equivalent")]
        while self.left.len() < index {
            let Some(unit) = self.pop_right() else {
                break;
            };
            self.push_left(unit);
        }
        // gamma-equivalent: loop.break_to_continue on `break` -> `continue`; invariant: pop_left cannot fail while left.len() > index, so the break is unreachable; re-derive when: the reason's invariant stops holding
        // #[gamma::skip(loop.break_to_continue, reason = "pop_left cannot fail while left.len() > index, so the break is unreachable", tag = "equivalent")]
        while self.left.len() > index {
            let Some(unit) = self.pop_left() else {
                break;
            };
            self.push_right(unit);
        }
    }
}
