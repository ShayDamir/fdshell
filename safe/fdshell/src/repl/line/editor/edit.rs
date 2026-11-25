// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The keymap's answer carried out: the dispatch from an [`Action`] to the buffer,
//! the kill ring and the cursor — the insert, the two backspaces, delete-char, the
//! moves, the three kills, the yank, and accept-line. Every action here is infallible:
//! at the ends of the line the buffer's own operations do nothing (measured), so a key
//! with nothing to do leaves no trace and the redraw says so.
//!
//! A movement is also what ends the kill chain (see [`crate::repl::line::editor::kill`],
//! measured); an insertion is not.

use alloc::vec::Vec;

use crate::completion::word::is_break;
use crate::completion::{Decision, decide};
use crate::repl::line::editor::buffer::Buffer;
use crate::repl::line::editor::map::Action;
use crate::repl::line::editor::redraw::repaint;
use crate::repl::line::keys::Key;

use super::Editor;

impl Editor {
    /// The keymap's answer carried out: what the action leaves for the terminal, the
    /// line on the way out, and whether the key is the **caller's** end of input. The
    /// first half is the bytes the action adds **before** the redraw — only the
    /// completion's list arm adds any — and the second is accept-line's answer, empty for
    /// every other key. The three byte-value keys of task #645 are answered by
    /// [`crate::repl::line::editor::policy`], which delegates the rest here; the Ctrl+`D`
    /// guard it owns is the emptiness, and the delete it does itself is the arm below,
    /// which adds no byte because the redraw reports it.
    pub(crate) fn apply(&mut self, action: Action, key: Key) -> (Vec<u8>, Option<Vec<u8>>, bool) {
        match action {
            Action::Insert => self.buffer.insert_key(key),
            Action::Rubout => self.buffer.rubout(),
            Action::DeleteChar => self.buffer.delete_char(),
            Action::Backward => self.moved(|buffer| buffer.backward()),
            Action::Forward => self.moved(|buffer| buffer.forward()),
            Action::Home => self.moved(|buffer| buffer.home()),
            Action::End => self.moved(|buffer| buffer.end()),
            Action::KillForward => self.kill_forward(),
            Action::KillBackward => self.kill_backward(),
            Action::WordRubout => self.word_rubout(),
            Action::Yank => self.yank(),
            Action::HistoryPrevious => self.recall_up(),
            Action::HistoryNext => self.recall_down(),
            Action::Complete => return (self.complete(), None, false),
            Action::Accept => return (Vec::new(), Some(self.buffer.bytes_out()), false),
            // The keys [`policy`] answers on its own, and `Unbound`: nothing to do here, no
            // bytes, no accept, no end of input.
            _ => {}
        }
        (Vec::new(), None, false)
    }

    /// Tab, the key #647 binds: the word under the cursor, the provider's answer for it,
    /// and the three arms the measurement pins. The insert is the buffer's own work, so
    /// it adds no byte — the redraw reports it; the list is bytes, and it comes with the
    /// repaint the redraw cannot produce for a buffer that did not change (measured: bash
    /// prints the list, then redisplays prompt and line); the no-candidate arm adds
    /// nothing at all.
    fn complete(&mut self) -> Vec<u8> {
        let (start, word) = self.buffer.word_at(is_break);
        let decision = decide(
            &*self.provider,
            &self.buffer.bytes_out(),
            self.buffer.cursor(),
            &word,
            self.last_word.as_deref(),
            self.screen_width,
        );
        self.last_word = Some(word);
        match decision {
            Decision::Insert(text) => {
                self.buffer.replace_region(start, &text);
                Vec::new()
            }
            Decision::List(mut added) => {
                added.extend(repaint(
                    &mut self.shown,
                    &self.prompt,
                    self.prompt_width,
                    &self.buffer,
                    self.screen_width,
                ));
                added
            }
            Decision::Nothing => Vec::new(),
        }
    }

    /// A movement: the cursor moves, and the kill chain ends with it (measured: a
    /// movement between two kills gives the yank a slot of its own).
    fn moved(&mut self, what: impl FnOnce(&mut Buffer)) {
        what(&mut self.buffer);
        self.ring.note_movement();
    }

    /// Ctrl+K: from the cursor to the end of the line. At the end there is nothing
    /// to kill, and nothing happens (measured, and pinned).
    fn kill_forward(&mut self) {
        let cursor = self.buffer.cursor();
        self.kill(cursor, self.buffer.len());
    }

    /// Ctrl+U: back to the start of the line; at the start, the same no-op.
    fn kill_backward(&mut self) {
        let cursor = self.buffer.cursor();
        self.kill(0, cursor);
    }

    /// Ctrl+W: the measured region — back over trailing whitespace and the word,
    /// stopping at the whitespace before it, which stays.
    fn word_rubout(&mut self) {
        let Some(from) = self.buffer.word_region() else {
            return;
        };
        let cursor = self.buffer.cursor();
        self.kill(from, cursor);
    }

    /// One kill: the region's bytes go to the ring (which accumulates them per the
    /// measured rule), the units leave the buffer, and the cursor lands at the
    /// region's start.
    fn kill(&mut self, from: usize, to: usize) {
        let text = self.buffer.take_region(from, to);
        self.ring.push(text);
    }

    /// Ctrl+Y: insert the newest slot at the cursor; an empty ring does nothing
    /// (measured against bash).
    fn yank(&mut self) {
        let Some(bytes) = self.ring.yank() else {
            return;
        };
        self.buffer.insert_bytes(bytes);
    }
}
