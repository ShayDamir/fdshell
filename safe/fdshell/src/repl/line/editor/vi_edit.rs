// mutants: --include-test fdshell --include-test repl

//! The vi command set's buffer work (#864), split out of [`edit`] because
//! the motion regions and the kill-chain and clamp rules it owns would
//! have crossed STYLE.md §2.2's ceiling there. The pending resolution is
//! [`vi`]'s and the change's insert entry is [`policy`]'s; this module
//! carries out the delete, the yank and the paste.

use crate::repl::line::editor::vi::ViMotion;

use super::Editor;

impl Editor {
    /// Normal's `x` (#864): delete the unit under the cursor onto the kill
    /// ring; at the end of the line there is nothing to delete.
    pub(crate) fn delete_char_kill(&mut self) {
        let cursor = self.buffer.cursor();
        let to = (cursor + 1).min(self.buffer.len());
        self.kill(cursor, to);
        self.clamp_after_delete();
    }

    /// A vi delete: the region the motion names goes to the kill ring, and
    /// the cursor lands at the region's start, clamped onto the last unit
    /// when the delete reached the end of the line. A vi delete ends the
    /// kill chain (measured: `dd` after a Ctrl+K yanks only the `dd`, the
    /// Ctrl+K's slot having been ended by the move to the start).
    pub(crate) fn vi_delete(&mut self, motion: ViMotion) {
        self.vi_delete_change(motion, false);
    }

    /// A vi change's delete half, with [`Self::vi_delete`]'s chain and clamp
    /// rules: `cw` stops at the end of the word under the cursor rather
    /// than the next word's start.
    pub(crate) fn vi_delete_change(&mut self, motion: ViMotion, change: bool) {
        let (from, to) = self.vi_region(motion, change);
        self.ring.note_movement();
        self.kill(from, to);
        self.clamp_after_delete();
    }

    /// A vi yank: the region the motion names goes to the kill ring without
    /// deleting, and the cursor stays put. Like a kill it joins the chain:
    /// a `yy` right after a Ctrl+K accumulates into the same slot
    /// (measured 2026-12-30), so it does not end the chain first.
    pub(crate) fn vi_yank(&mut self, motion: ViMotion) {
        let (from, to) = self.vi_region(motion, false);
        let text = self.buffer.bytes_in(from, to);
        self.ring.push(text);
    }

    /// The region a vi motion names from the cursor; `change` narrows
    /// `w` to the end of the word under the cursor (`cw`). The cursor
    /// clamps to the last unit, as in normal mode (measured: `dw`/`db`/
    /// `d$` from the end of the line act on the last unit).
    fn vi_region(&self, motion: ViMotion, change: bool) -> (usize, usize) {
        let cursor = self
            .buffer
            .cursor()
            .min(self.buffer.len().saturating_sub(1));
        match motion {
            ViMotion::Backward => (cursor.saturating_sub(1), cursor),
            ViMotion::Forward => (cursor, (cursor + 1).min(self.buffer.len())),
            ViMotion::Home => (0, cursor),
            ViMotion::End => (cursor, self.buffer.len()),
            ViMotion::WordForward => {
                let to = if change {
                    self.buffer.word_end()
                } else {
                    self.buffer.forward_word_start()
                };
                (cursor, to)
            }
            ViMotion::WordBackward => (self.buffer.backward_word_start(), cursor),
            ViMotion::Line => (0, self.buffer.len()),
        }
    }

    /// Normal's `p` (#864): one unit forward, then insert the newest slot,
    /// leaving the cursor on the last pasted unit; an empty ring leaves
    /// only the forward move.
    pub(crate) fn paste(&mut self) {
        self.moved(|buffer| buffer.forward());
        let Some(bytes) = self.ring.yank() else {
            return;
        };
        let before = self.buffer.len();
        self.buffer.insert_bytes(bytes);
        if self.buffer.len() > before {
            self.buffer.backward();
        }
    }

    /// A vi delete that reached the end of the line leaves the cursor at
    /// the new end (`dl` on `abcd` answers `abc` with the cursor on `c`);
    /// move it onto the last unit.
    pub(crate) fn clamp_after_delete(&mut self) {
        if self.buffer.len() != 0 && self.buffer.cursor() >= self.buffer.len() {
            self.buffer.backward();
        }
    }
}
