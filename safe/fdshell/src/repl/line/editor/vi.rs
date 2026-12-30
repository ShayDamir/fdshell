// mutants: --include-test fdshell --include-test repl

//! The vi command set's pending first key (#864): `d`/`y`/`c` arm a pending
//! state that the next key completes or cancels, measured against bash
//! 5.3.9 on a real pty (2026-12-30). A motion completes it — `h`/`l` one
//! unit, `0`/`$` the ends, `w`/`b` the word regions, and the first key
//! again for `dd`/`yy` — while a printable non-motion (`x`, `i`, `z`, or
//! the other prefix) and a control byte are consumed, clearing the pending
//! state and doing nothing. The named keys (arrows, Home, End, Delete,
//! PageUp/Down, `ESC`) keep their insert bindings, pending cleared.
//! `j`/`k` are next/prev history, like Up/Down (measured 2026-12-30: `k`
//! recalls the previous command on a single line too). Pending is
//! per-prompt by construction: a new prompt builds a new editor.
//!
//! The single keys are [`crate::repl::line::editor::map`] 's Normal arms;
//! this module owns only the memory between two keys.

use crate::repl::line::editor::map::{Action, action_for};
use crate::repl::line::keymap::Keymap;
use crate::repl::line::keys::Key;

use super::Editor;

/// What a pending vi first key (`d`/`y`/`c`) does once a motion completes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViOp {
    /// `d`: delete the region the motion names.
    Delete,
    /// `y`: put the region the motion names on the kill ring.
    Yank,
    /// `c`: delete the region the motion names and enter insert.
    Change,
}

/// The motion that completes a pending vi first key (#864).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViMotion {
    /// `h`: one unit back.
    Backward,
    /// `l`: one unit forward.
    Forward,
    /// `0`: the start of the line.
    Home,
    /// `$`: the end of the line.
    End,
    /// `w`: to the start of the next word.
    WordForward,
    /// `b`: to the start of the word before the cursor.
    WordBackward,
    /// The first key again (`dd`/`yy`): the whole line.
    Line,
}

impl Editor {
    /// The keymap's answer, with the pending vi prefix resolved first
    /// (#864): insert mode and an unarmed normal key go straight to the
    /// map; `d`/`y`/`c` arm the pending state and answer `Unbound` (no
    /// bytes), and an armed key is completed or cancelled by
    /// [`Self::complete_pending`].
    pub(crate) fn vi_action(&mut self, key: Key) -> Action {
        if self.mode != Keymap::Normal {
            return action_for(key, self.mode);
        }
        if let Some(op) = self.pending.take() {
            return self.complete_pending(op, key);
        }
        match key {
            Key::Char('d') => {
                self.pending = Some(ViOp::Delete);
                Action::Unbound
            }
            Key::Char('y') => {
                self.pending = Some(ViOp::Yank);
                Action::Unbound
            }
            Key::Char('c') => {
                self.pending = Some(ViOp::Change);
                Action::Unbound
            }
            _ => action_for(key, self.mode),
        }
    }

    /// The key after a pending first key. The motion arms complete the
    /// command as a [`Action::Vi`]; a repeated `d`/`y` completes `dd`/`yy`
    /// as the whole line. A printable non-motion, a byte fallback and a
    /// control byte are consumed (pending cleared by the `take` in
    /// [`Self::vi_action`], `Unbound`); the named keys fall through to the
    /// map, acting as they do unarmed.
    fn complete_pending(&mut self, op: ViOp, key: Key) -> Action {
        match key {
            Key::Char('d') if op == ViOp::Delete => Action::Vi(ViOp::Delete, ViMotion::Line),
            Key::Char('y') if op == ViOp::Yank => Action::Vi(ViOp::Yank, ViMotion::Line),
            Key::Char('h') => Action::Vi(op, ViMotion::Backward),
            Key::Char('l') => Action::Vi(op, ViMotion::Forward),
            Key::Char('0') => Action::Vi(op, ViMotion::Home),
            Key::Char('$') => Action::Vi(op, ViMotion::End),
            Key::Char('w') => Action::Vi(op, ViMotion::WordForward),
            Key::Char('b') => Action::Vi(op, ViMotion::WordBackward),
            Key::Char(_) | Key::Byte(_) | Key::Control(_) => Action::Unbound,
            _ => action_for(key, Keymap::Normal),
        }
    }
}
