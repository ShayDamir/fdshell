// mutants: --include-test fdshell --include-test repl

//! Tab's answer, kept apart from the dispatch that runs it: the word under the
//! cursor, the provider's answer for it, and the arms the measurement pins — the
//! insert the buffer does itself, the list this file emits, and the no-candidate
//! silence. The dispatch is `edit`'s; only the list arm adds bytes of its own,
//! with the repaint the redraw cannot produce for a buffer that did not change.

use alloc::vec::Vec;

use crate::completion::word::is_break;
use crate::completion::{Decision, decide};
use crate::repl::line::editor::redraw::repaint_into;

use super::Editor;

impl Editor {
    /// Tab, the key #647 binds: the word under the cursor, the provider's answer for it,
    /// and the arms the measurement pins. The insert is the buffer's own work, so
    /// it adds no byte — the redraw reports it; the list is bytes, and it comes with the
    /// repaint the redraw cannot produce for a buffer that did not change (measured: bash
    /// prints the list, then redisplays prompt and line); the no-candidate arm adds
    /// nothing at all.
    pub(crate) fn complete(&mut self) -> Vec<u8> {
        let (start, word) = self.buffer.word_at(is_break);
        let decision = decide(
            &*self.provider,
            &self.buffer.bytes_out(),
            self.buffer.cursor(),
            &word,
            self.last_word.as_deref(),
            self.screen_width,
        );
        match decision {
            Decision::Insert(text) => {
                self.buffer.replace_region(start, &text);
                // The word under the cursor is now the inserted text's
                // tail (the LCP, or the candidate minus its append byte
                // once a trailing space breaks it), so re-derive it:
                // the repeat Tab compares `previous` with the current
                // word, and only the re-derived word makes a second
                // consecutive Tab list.
                self.last_word = Some(self.buffer.word_at(is_break).1);
                Vec::new()
            }
            Decision::List(mut added) => {
                self.last_word = Some(word);
                repaint_into(
                    &mut self.shown,
                    &self.prompt,
                    self.prompt_width,
                    &mut self.buffer,
                    self.screen_width,
                    &mut added,
                );
                added
            }
            Decision::Nothing => {
                self.last_word = Some(word);
                Vec::new()
            }
        }
    }
}
