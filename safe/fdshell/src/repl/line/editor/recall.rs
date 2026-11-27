// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The recall: the two keys that move the buffer through the list (task #644), and the
//! per-prompt state that makes the walk return where it started.
//!
//! The measured rules themselves — the index walk, and what each key answers at the ends
//! of the list — live in `crate::history::policy`, because that is where the list's policy
//! lives and where the rows that pin it run in-process. This file is the buffer's half:
//! ask the policy, put the answer in the buffer **through the decoder** (the yank's and the
//! completion's path, so no fourth copy of the UTF-8 rule), and let the redraw do the
//! layout. Measured on a pty (bash 5.3.9, 2026-11-25), and pinned by the golden rows in
//! [`crate::repl::line::editor::tests`]: from the bottom `Up` is the newest entry and the
//! cursor lands at the **end** of the recalled line; each further `Up` is the entry before
//! it and past the top the key does nothing; `Down` walks back and the bottom slot answers
//! the line that was there before the first movement — including an empty one; a `Down`
//! from the bottom does nothing. Nothing here consults the kill ring: the recalled text was
//! not killed, and the buffer is replaced through the completion's own path.

use alloc::vec::Vec;

use crate::history::policy::{self, Direction};

use super::Editor;

/// The walk's state, kept by the editor so it is **per prompt**: `at` is the entry the
/// buffer currently shows (`None` = the bottom slot), and `saved` is the line that was in
/// the buffer before the first movement — the bottom slot the walk returns to.
pub(crate) struct Recall {
    at: Option<usize>,
    saved: Vec<u8>,
}

impl Recall {
    /// A walk that has not started: at the bottom, with nothing saved yet.
    pub(crate) fn new() -> Self {
        Self {
            at: None,
            saved: Vec::new(),
        }
    }
}

impl Editor {
    /// `Up`: one entry back through the list.
    pub(crate) fn recall_up(&mut self) {
        self.walk(Direction::Up);
    }

    /// `Down`: one entry forward, and past the newest entry the bottom slot again.
    pub(crate) fn recall_down(&mut self) {
        self.walk(Direction::Down);
    }

    /// One step of the walk: the policy answers for the current state, the first movement
    /// out of the bottom captures the line that was typed, and the buffer becomes the
    /// answer with the cursor at its end (`landing` is the same walk, seen from the state's
    /// side). A key the policy answers nothing for leaves every bit of state alone.
    fn walk(&mut self, direction: Direction) {
        let Some(bytes) =
            policy::recall(&self.history, self.recall.at, direction, &self.recall.saved)
        else {
            return;
        };
        if self.recall.at.is_none() {
            self.recall.saved = self.buffer.bytes_out();
        }
        self.recall.at = self.landing(direction);
        self.buffer.replace_region(0, &bytes);
    }

    /// The slot the key lands on, `None` being the bottom slot — the walk's own rules
    /// (measured), which the answer above was read from: up from the bottom is the newest
    /// entry, up from an entry is the one before it, down from an entry is the one after it
    /// or the bottom when there is none, and down from the bottom does not get here.
    fn landing(&self, direction: Direction) -> Option<usize> {
        match (self.recall.at, direction) {
            (None, Direction::Up) => self.history.len().checked_sub(1),
            (Some(at), Direction::Up) => at.checked_sub(1),
            (Some(at), Direction::Down) => (at + 1 < self.history.len()).then_some(at + 1),
            (None, Direction::Down) => None,
        }
    }
}

#[cfg(test)]
mod tests;
