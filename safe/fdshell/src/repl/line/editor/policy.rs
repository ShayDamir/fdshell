// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The three keys task #645 binds on their byte values, answered where the editor can
//! answer: `delete-char-or-eof` and the clear-and-redraw are pure state — keys in, bytes
//! out, no syscall — and the interrupt is only a **flag**, because the decision of what an
//! interrupt means belongs to the trap table and the bytes it owes are the session's.
//!
//! Every other action is delegated to [`crate::repl::line::editor::edit`] untouched; the
//! emptiness guard of Ctrl+`D` lives here, which is why `edit.rs` answers the delete and
//! nothing else. `redraw::step` reports the delete for free (the plan's rule: an edit adds
//! no bytes of its own, the redraw reports it), so only the clear adds any — the clear
//! primitives and the full repaint the completion list arm already composes.

use alloc::vec::Vec;

use crate::repl::line::editor::map::Action;
use crate::repl::line::editor::{Outcome, redraw};
use crate::repl::line::keys::Key;

use super::Editor;

impl Editor {
    /// One key's answer, with the three byte-value keys decided here and every other action
    /// handed to [`crate::repl::line::editor::edit`]. The bytes an action adds itself come
    /// **first**, before the redraw the caller appends.
    pub(crate) fn policy(&mut self, action: Action, key: Key) -> Outcome {
        match action {
            Action::DeleteCharOrEof => {
                if self.buffer.len() == 0 {
                    return answer(Vec::new(), true, false);
                }
                self.buffer.delete_char();
                answer(Vec::new(), false, false)
            }
            Action::ClearScreen => {
                let mut bytes = redraw::push::CLEAR.to_vec();
                bytes.extend(redraw::repaint(
                    &mut self.shown,
                    &self.prompt,
                    self.prompt_width,
                    &self.buffer,
                    self.screen_width,
                ));
                answer(bytes, false, false)
            }
            Action::Interrupt => answer(Vec::new(), false, true),
            action => {
                let (bytes, accepted, eof) = self.apply(action, key);
                Outcome {
                    bytes,
                    accepted,
                    eof,
                    interrupted: false,
                }
            }
        }
    }
}

/// An answer with no line on the way out: the bytes the key adds itself, and the two flags
/// its owner acts on — the caller's end of input (#643) and the interrupt (#645).
fn answer(bytes: Vec<u8>, eof: bool, interrupted: bool) -> Outcome {
    Outcome {
        bytes,
        accepted: None,
        eof,
        interrupted,
    }
}
