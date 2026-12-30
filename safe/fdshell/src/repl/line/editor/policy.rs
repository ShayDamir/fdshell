// mutants: --include-test fdshell --include-test repl

//! The three keys task #645 binds on their byte values, answered where the editor can
//! answer: `delete-char-or-eof` and the clear-and-redraw are pure state — keys in, bytes
//! out, no syscall — and the interrupt is only a **flag**, because the decision of what an
//! interrupt means belongs to the trap table and the bytes it owes are the session's.
//!
//! Every other action is delegated to [`crate::repl::line::editor::edit`] untouched; the
//! emptiness guard of Ctrl+`D` lives here, which is why `edit.rs` answers the delete and
//! nothing else. `redraw::step_into` reports the delete for free (the plan's rule: an edit adds
//! no bytes of its own, the redraw reports it), so only the clear adds any — the clear
//! primitives and the full repaint the completion list arm already composes.
//!
//! The mode transitions (#775) are decided here too, on the same shape: the arm sets
//! the mode, moves the cursor as bash measures (lone `ESC` one unit back onto the last
//! unit, `a` one forward, `A` to the end, `I` to the start, `i` no move — measured
//! 2026-12-23), and reports the change on the outcome; the redraw reports the move, so
//! the arm adds no bytes of its own. A lone `ESC` already in normal mode changes
//! nothing, and reports no change. The vi change (`c` + motion, #864) is the same
//! shape: the delete is [`crate::repl::line::editor::edit`]'s, then insert.

use alloc::vec::Vec;

use crate::repl::line::editor::map::Action;
use crate::repl::line::editor::vi::ViOp;
use crate::repl::line::editor::{Outcome, redraw};
use crate::repl::line::keymap::Keymap;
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
                    return answer(Vec::new(), true, false, None);
                }
                self.buffer.delete_char();
                answer(Vec::new(), false, false, None)
            }
            Action::ClearScreen => {
                let mut bytes = Vec::new();
                bytes.extend_from_slice(redraw::push::CLEAR);
                redraw::repaint_into(
                    &mut self.shown,
                    &self.prompt,
                    self.prompt_width,
                    &mut self.buffer,
                    self.screen_width,
                    &mut bytes,
                );
                answer(bytes, false, false, None)
            }
            Action::Interrupt => answer(Vec::new(), false, true, None),
            Action::ToNormal => {
                if self.mode == Keymap::Normal {
                    return answer(Vec::new(), false, false, None);
                }
                self.mode = Keymap::Normal;
                self.buffer.backward();
                answer(Vec::new(), false, false, Some(Keymap::Normal))
            }
            Action::InsertEntry => {
                self.mode = Keymap::Insert;
                answer(Vec::new(), false, false, Some(Keymap::Insert))
            }
            Action::Append => {
                self.mode = Keymap::Insert;
                self.buffer.forward();
                answer(Vec::new(), false, false, Some(Keymap::Insert))
            }
            Action::AppendEnd => {
                self.mode = Keymap::Insert;
                self.buffer.end();
                answer(Vec::new(), false, false, Some(Keymap::Insert))
            }
            Action::InsertAtHome => {
                self.mode = Keymap::Insert;
                self.buffer.home();
                answer(Vec::new(), false, false, Some(Keymap::Insert))
            }
            // A vi change (#864): the delete the motion names, then insert
            // at the region's start — the cursor `vi_delete_change` leaves,
            // so the typed key lands there (measured: `cw` on `aa bb` with
            // the cursor on the last `b` deletes it, and the next letter
            // inserts where it was).
            Action::Vi(ViOp::Change, motion) => {
                self.vi_delete_change(motion, true);
                self.mode = Keymap::Insert;
                answer(Vec::new(), false, false, Some(Keymap::Insert))
            }
            action => {
                let (bytes, accepted, eof) = self.apply(action, key);
                Outcome {
                    bytes,
                    accepted,
                    eof,
                    interrupted: false,
                    mode: None,
                }
            }
        }
    }
}

/// An answer with no line on the way out: the bytes the key adds itself, and the flags
/// its owner acts on — the caller's end of input (#643), the interrupt (#645) and the
/// mode change (#775), `Some(new)` only when the mode actually changed.
fn answer(bytes: Vec<u8>, eof: bool, interrupted: bool, mode: Option<Keymap>) -> Outcome {
    Outcome {
        bytes,
        accepted: None,
        eof,
        interrupted,
        mode,
    }
}
