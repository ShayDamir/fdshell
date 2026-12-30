// mutants: --include-test fdshell --include-test repl

//! The edit buffer: the units on either side of the cursor as two stacks —
//! `left` in order, `right` reversed — so an insert, a rubout and a delete
//! are pushes and pops at the inner ends, not memmoves through the line.
//! The cursor is `left`'s length. The cursor's own moves and the word-rubout
//! region are in [`cursor`], the vi word moves and word regions in [`word`]; the answers the redraw and the completion
//! provider ask are in [`inspect`]; the stack pushes and pops that keep the
//! prefix widths in step are in [`stack`]. The decoder-backed inserts and the
//! region removals are in [`region`].
//!
//! The operations do nothing at the ends of the line (measured, and pinned in
//! `editor/tests.rs`). The line's bytes on the way out are the units' bytes in
//! order — a NUL byte survives, because the buffer is units of bytes and the line is
//! bytes. Edits record the first unit they changed in `dirty_from`, which the
//! redraw reads once and [`Self::note_shown`] clears when the display is
//! remembered; movements never set it.

use alloc::vec::Vec;

use crate::repl::line::keys::Key;

pub(crate) mod cursor;
pub(crate) mod inspect;
pub(crate) mod region;
pub(crate) mod stack;
pub(crate) mod unit;
pub(crate) mod word;

pub(crate) use unit::Unit;

/// The buffer, as two stacks around the cursor.
#[derive(Debug, Default)]
pub(crate) struct Buffer {
    left: Vec<Unit>,
    right: Vec<Unit>,
    left_widths: Vec<usize>,
    right_widths: Vec<usize>,
    width: usize,
    dirty_from: Option<usize>,
    /// Scratch for `insert_bytes`: the decoder's keys, reused across inserts
    /// (yank and completion) instead of a fresh allocation per insert.
    keys: Vec<Key>,
}

impl Buffer {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn cursor(&self) -> usize {
        self.left.len()
    }

    pub(crate) fn len(&self) -> usize {
        self.left.len() + self.right.len()
    }

    /// Insert the key's unit at the cursor (the printable insert, and the bytes
    /// the decoder passes through).
    pub(crate) fn insert_key(&mut self, key: Key) {
        if let Some(unit) = Unit::from_key(key) {
            let index = self.left.len();
            self.push_left(unit);
            self.mark_dirty(index);
        }
    }

    /// Backspace — DEL and Ctrl+H are the two spellings of one action: rub out the
    /// unit before the cursor.
    pub(crate) fn rubout(&mut self) {
        if self.pop_left().is_some() {
            self.mark_dirty(self.left.len());
        }
    }

    /// Delete (`ESC[3~`): rub out the unit at the cursor; at the end of the line
    /// there is nothing to delete.
    pub(crate) fn delete_char(&mut self) {
        if self.pop_right().is_some() {
            self.mark_dirty(self.left.len());
        }
    }

    /// The display is as remembered: forget the first changed unit, so the next
    /// redraw that finds no edit moves the cursor only.
    pub(crate) fn note_shown(&mut self) {
        self.dirty_from = None;
    }

    fn mark_dirty(&mut self, index: usize) {
        self.dirty_from = Some(
            self.dirty_from
                .map_or(index, |earliest| earliest.min(index)),
        );
    }
}

#[cfg(test)]
mod tests;
