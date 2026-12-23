// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The keymap: the bindings task #642 names — printable insert, DEL and Ctrl+H,
//! Delete, the four arrows and Home/End, Ctrl+A/B/E/F, Ctrl+K/U/W, Ctrl+Y, and
//! Ctrl+M/Ctrl+J as accept-line — plus Tab as the completion action (#647), Ctrl+D as
//! `delete-char-or-eof` (#645: the empty line's end of input, the character under the
//! cursor otherwise), Ctrl+L as the clear-screen-and-redraw (#645), Up/Down as the
//! history recall (#644), and the answer for everything else.
//!
//! The default is insert, because that is readline's documented default for a key
//! nothing is bound to (task #641's pass-through rule: an unknown sequence answers
//! one key per byte, and an unbound byte inserts). The exceptions are the keys whose
//! owners bind them — Ctrl+`D`, Ctrl+`L` and Ctrl+`C` (#645) — and the decoder's other
//! named keys (PageUp, PageDown, a lone ESC): the three #645 keys answer their own
//! action, PageUp/PageDown do nothing here, their rows pinning "the owner binds it",
//! not support, and a lone `ESC` is the mode key (#775). Ctrl+`C` is bound here
//! although bash's `bind -p` lists no `"\C-c"` keymap entry at all — readline handles
//! the interrupt key itself — which is exactly why the binding lives on the byte value:
//! the byte arrives, and the action says the answer is not the editor's
//! ([`crate::repl::line::editor::policy`]).
//!
//! The byte values are the decoder's own names: the C0 band and DEL are reported as
//! the byte, because the bytes cannot tell which key the user pressed (Tab is
//! Ctrl+I, Enter is Ctrl+M, Backspace is DEL on most terminals and Ctrl+H on others
//! — the decoder's doc, and the reason the map binds values).

use crate::repl::line::keymap::Keymap;
use crate::repl::line::keys::Key;

/// What one key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Insert the key's own unit at the cursor: printable keys, and the bytes the
    /// byte-fallback rule and the byte-named band answer.
    Insert,
    /// Backspace: DEL (`0x7f`) and Ctrl+H (`0x08`) are the two spellings of one
    /// action.
    Rubout,
    /// Delete (`ESC[3~`).
    DeleteChar,
    /// Ctrl+B and the left arrow: one unit back.
    Backward,
    /// Ctrl+F and the right arrow: one unit forward.
    Forward,
    /// Ctrl+A and Home: the start of the line.
    Home,
    /// Ctrl+E and End: the end of the line.
    End,
    /// Ctrl+K: kill to the end of the line.
    KillForward,
    /// Ctrl+U: kill back to the start of the line.
    KillBackward,
    /// Ctrl+W: the word-rubout region.
    WordRubout,
    /// Ctrl+Y: insert the newest kill-ring slot at the cursor.
    Yank,
    /// Tab (`0x09`, which is Ctrl+I): the completion seam's answer, carried out by the
    /// policy in [`crate::completion`].
    Complete,
    /// Ctrl+M and Ctrl+J: the line, on the way out.
    Accept,
    /// Ctrl+D (`0x04`) — readline's `delete-char-or-eof`, both halves on one byte value.
    /// On an **empty** line it is the caller's end of input: the session restores the
    /// terminal mode and answers EOF (#643). On a line with text it deletes the unit
    /// under the cursor (#645), and at the end of the line there is nothing under the
    /// cursor, which the buffer already answers as a no-op.
    DeleteCharOrEof,
    /// Ctrl+L (`0x0c`): clear the screen and redraw the prompt, the buffer and the
    /// cursor — bash's `clear-screen` on this host, measured 2026-11-25. The buffer is
    /// kept, and the redraw is the ordinary full repaint the completion list arm uses.
    ClearScreen,
    /// Ctrl+C (`0x03`): the interrupt. The editor answers only a **flag** — the decision
    /// of what an interrupt means belongs to the trap table, and the bytes it owes are the
    /// session's ([`crate::repl::line::editor::policy`], task #645).
    Interrupt,
    /// The two history keys (#644): the recall walk up the list and back down, the
    /// measured rules of which are `crate::history::policy`'s and the buffer work of
    /// which is [`crate::repl::line::editor::recall`]'s.
    HistoryPrevious,
    HistoryNext,
    /// Not bound in #642: its owner binds it, and nothing happens until it does.
    Unbound,
    /// A lone `ESC` (#775): insert → normal. In normal it is already normal, so
    /// the policy answers no change.
    ToNormal,
    /// Normal's `i`: enter insert at the cursor, which stays on its unit.
    InsertEntry,
    /// Normal's `a`: enter insert one unit forward, past the unit under the cursor.
    Append,
    /// Normal's `A`: enter insert at the end of the line.
    AppendEnd,
    /// Normal's `I`: enter insert at the start of the line.
    InsertAtHome,
}

/// The binding of one key, for the keys task #642 names (Ctrl+A is the start of the
/// line and Ctrl+E its end, as readline binds them; Ctrl+B/F are the single-step
/// moves). The decoder's codepoint and byte-fallback keys need no arm: the default is
/// insert, so the catch-all below is their rule, and an arm that restates it is a
/// duplicate (CATCHING_MUTANTS rule 6/11) — the arms that are NOT the default are the
/// ones that belong here. In the normal mode (#775) the printable keys are the mode
/// keys `i`/`a`/`A`/`I` and every other printable key inserts nothing; the control
/// and named keys keep their insert-mode bindings.
pub(crate) fn action_for(key: Key, mode: Keymap) -> Action {
    if let Keymap::Normal = mode {
        match key {
            Key::Char('i') => return Action::InsertEntry,
            Key::Char('a') => return Action::Append,
            Key::Char('A') => return Action::AppendEnd,
            Key::Char('I') => return Action::InsertAtHome,
            Key::Char(_) | Key::Byte(_) => return Action::Unbound,
            _ => {}
        }
    }
    match key {
        Key::Control(0x08) | Key::Control(0x7f) => Action::Rubout,
        Key::Control(0x01) | Key::Home => Action::Home,
        Key::Control(0x05) | Key::End => Action::End,
        Key::Control(0x02) | Key::Left => Action::Backward,
        Key::Control(0x06) | Key::Right => Action::Forward,
        Key::Delete => Action::DeleteChar,
        Key::Control(0x0b) => Action::KillForward,
        Key::Control(0x15) => Action::KillBackward,
        Key::Control(0x17) => Action::WordRubout,
        Key::Control(0x19) => Action::Yank,
        Key::Control(0x09) => Action::Complete,
        Key::Control(0x0a) | Key::Control(0x0d) => Action::Accept,
        Key::Control(0x04) => Action::DeleteCharOrEof,
        Key::Control(0x0c) => Action::ClearScreen,
        Key::Control(0x03) => Action::Interrupt,
        Key::Up => Action::HistoryPrevious,
        Key::Down => Action::HistoryNext,
        Key::Escape => Action::ToNormal,
        Key::PageUp | Key::PageDown => Action::Unbound,
        _ => Action::Insert,
    }
}
