// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The keymap: the bindings task #642 names — printable insert, DEL and Ctrl+H,
//! Delete, the four arrows and Home/End, Ctrl+A/B/E/F, Ctrl+K/U/W, Ctrl+Y, and
//! Ctrl+M/Ctrl+J as accept-line — plus Tab as the completion action (#647), Ctrl+D as
//! the empty line's end of input (#643), Up/Down as the history recall (#644), and the
//! answer for everything else.
//!
//! The default is insert, because that is readline's documented default for a key
//! nothing is bound to (task #641's pass-through rule: an unknown sequence answers
//! one key per byte, and an unbound byte inserts). The exceptions are the keys whose
//! owners bind them — Ctrl+L (#645) — and the decoder's other named
//! keys (PageUp, PageDown, a lone ESC): they do nothing here, and their rows pin "the
//! owner binds it", not support. Ctrl+`D` is bound **half** here: the empty line's
//! answer is the session's end of input (#643); on a line with text, readline's
//! `delete-char-or-eof` is #645's, and the row that feeds it says so.
//!
//! The byte values are the decoder's own names: the C0 band and DEL are reported as
//! the byte, because the bytes cannot tell which key the user pressed (Tab is
//! Ctrl+I, Enter is Ctrl+M, Backspace is DEL on most terminals and Ctrl+H on others
//! — the decoder's doc, and the reason the map binds values).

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
    /// Ctrl+D (`0x04`): on an **empty** line, the caller's end of input — the session
    /// restores the terminal mode and answers EOF. On a line with text it does nothing
    /// (readline's `delete-char-or-eof` is #645's).
    EofOnEmptyLine,
    /// The two history keys (#644): the recall walk up the list and back down, the
    /// measured rules of which are `crate::history::policy`'s and the buffer work of
    /// which is [`crate::repl::line::editor::recall`]'s.
    HistoryPrevious,
    HistoryNext,
    /// Not bound in #642: its owner binds it, and nothing happens until it does.
    Unbound,
}

/// The binding of one key, for the keys task #642 names (Ctrl+A is the start of the
/// line and Ctrl+E its end, as readline binds them; Ctrl+B/F are the single-step
/// moves).
pub(crate) fn action_for(key: Key) -> Action {
    match key {
        Key::Char(_) | Key::Byte(_) => Action::Insert,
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
        Key::Control(0x04) => Action::EofOnEmptyLine,
        Key::Control(0x0c) => Action::Unbound,
        Key::Up => Action::HistoryPrevious,
        Key::Down => Action::HistoryNext,
        Key::PageUp | Key::PageDown | Key::Escape => Action::Unbound,
        _ => Action::Insert,
    }
}
