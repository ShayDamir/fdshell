// mutants: --include-test fdshell --include-test repl

//! The editor core epic #198 asked for: the edit buffer with its cursor, the
//! printable insert, backspace and delete, kill and yank, the move keys, and the
//! redraw built on task #640's width math. It is a **pure state machine — keys
//! in, bytes out** — so its golden rows need no tty and no syscall is inside it:
//! the caller owns the read and the write (that is #643's session), and flushes
//! the bytes this returns. The two facts the layout needs arrive as data — the
//! prompt's display width from #640 and the screen width from #639's
//! `TIOCGWINSZ` through [`screen`]'s rule — which is the LESSONS recipe ("move
//! the branch from syscall time into data a unit test reaches in-process").
//!
//! The byte primitives are **hardcoded** (README owns the wording), because the
//! crate is `no_std` and has no terminfo: cursor-left `\x08`, cursor-right
//! `\x1b[C`, the row moves `\x1b[A`/`\x1b[B`, `\r`, erase-eol `\x1b[K` — each one
//! the byte bash emits on this host, and each understood by every ANSI terminal,
//! `TERM=dumb` and the Linux console included. **Insert-char and delete-char are
//! not** among them — the one pair a dumb terminal may lack — so every edit is
//! one algorithm: move to the first changed column, reprint the tail, erase what
//! the tail left. bash's byte stream is the *layout* oracle (where the cursor
//! lands, where the line wraps), never the byte oracle: the rows pin
//! **fdshell's** stream, and where bash's bytes differ it is using its own
//! terminal's capabilities or its own cost optimizer.
//!
//! The cursor unit is the **codepoint** (epic decision 2) because the buffer is
//! the decoder's own key-units (task #641): `Key::Char` is one unit, a
//! byte-fallback byte is one unit, so movement never re-derives the UTF-8 rule
//! and the width math and the cursor provably agree — both ask
//! [`crate::repl::prompt::width`] the same question per unit. The kill ring
//! stores **bytes** (killed text as it had them) and a yank puts them back
//! through the decoder, so the units a yank inserts are the units the decoder
//! answers for those bytes — one rule, no fourth copy of it.
//!
//! Tab (#647) **is** bound here, to the completion seam ([`crate::completion`]): the
//! editor names only the trait and runs the policy the module documents.
//!
//! Out of scope here, and pinned as "the owner binds it" rather than as support:
//! bracketed paste and mouse reporting (epic decision 9), and the decoder's PageUp
//! and PageDown. The lone `ESC` is the mode key (#775): the editor holds the mode
//! the session seeded from `ShellState`, transitions it on the mode keys, and
//! reports every change on the outcome, so the session writes it back.
//! Task #646 contributes the
//! repaint on a width change — the width still arrives as data, never as a syscall
//! here — and nothing else. Raw mode, the read loop and the poll policy are #643's;
//! the accept-line newline is the session's, which is why accept-line itself
//! emits no bytes. Ctrl+`D` answers **both** its halves here (task #645's
//! [`policy`]): the empty line answers "the caller's end of input" — a flag on the outcome,
//! because the emptiness is the buffer's to know and the EOF is the session's to decide —
//! and a line with text loses the unit under the cursor, which the redraw reports.
//! Ctrl+`L` is the same shape: the clear and the repaint are the editor's bytes. Ctrl+`C`
//! is not: it leaves only the flag, because the trap table decides what an interrupt means.

pub(crate) mod screen;

mod buffer;
mod complete;
mod ctor;
mod edit;
mod kill;
mod map;
mod policy;
mod recall;
mod redraw;
mod vi;
mod vi_edit;

use alloc::{boxed::Box, vec::Vec};

use sys::ShortCStr;

use crate::completion::Provider;
use crate::repl::line::keymap::Keymap;
use crate::repl::line::keys::Key;

use buffer::Buffer;
use kill::KillRing;
use recall::Recall;
use redraw::shown::Shown;

/// The editor: the buffer with its cursor, the kill ring, the prompt and screen
/// widths it lays out against, the state as displayed, and the completion seam.
pub(crate) struct Editor {
    prompt: Vec<u8>,
    prompt_width: usize,
    screen_width: usize,
    buffer: Buffer,
    ring: KillRing,
    shown: Shown,
    provider: Box<dyn Provider>,
    /// The word the previous Tab asked about — `None` when no Tab has been pressed yet,
    /// which is what keeps the first Tab on an empty word from being the repeat
    /// (measured: the first Tab adds nothing, the repeat lists).
    last_word: Option<Vec<u8>>,
    /// The list, as **data**: the snapshot the session injected (#644). The editor never
    /// borrows the state and never makes a syscall, which is what keeps its rows
    /// in-process; the rules of the walk are `crate::history::policy`'s.
    history: Vec<ShortCStr>,
    /// The recall's own state, per prompt: a new prompt builds a new editor, so the walk
    /// starts over by construction and needs no reset code.
    recall: Recall,
    /// The editing mode (#775): seeded from `ShellState` by the session, transitioned
    /// by the mode keys, and reported on the outcome so the session writes it back.
    mode: Keymap,
    /// The pending vi first key (#864): `Some` between a `d`/`y`/`c` and the
    /// motion that completes it. Per prompt by construction, like `recall`.
    pending: Option<vi::ViOp>,
}

/// What one key leaves behind: the bytes the terminal needs — empty when nothing
/// moved — the line when the key was accept-line, and the end-of-input flag the
/// empty line's Ctrl+D answers (#643: the editor decides the emptiness, the session
/// decides the EOF). An empty line accepts as an empty line, which is how an empty
/// Enter returns nothing. The interrupt flag (#645) is the editor's whole answer to
/// Ctrl+`C`: it owns the buffer and the map, the trap table owns the decision, and the
/// session owns the bytes — so the flag is the only thing the editor can say. The
/// mode flag (#775) is the same shape: the editor owns the mode and reports the
/// change, the session writes it back to `ShellState`.
pub(crate) struct Outcome {
    pub(crate) bytes: Vec<u8>,
    pub(crate) accepted: Option<Vec<u8>>,
    pub(crate) eof: bool,
    pub(crate) interrupted: bool,
    /// The mode the key selected (#775): `Some(new)` only when the mode actually
    /// changed, `None` otherwise — the `eof`/`interrupted` flag precedent.
    pub(crate) mode: Option<Keymap>,
}

impl Editor {
    /// The prompt changed — its bytes, and with them the display width the line
    /// was laid out against: the next redraw repaints.
    pub(crate) fn set_prompt(&mut self, prompt: Vec<u8>, prompt_width: usize) {
        self.prompt = prompt;
        self.prompt_width = prompt_width;
    }

    /// The screen width, from `TIOCGWINSZ`'s column count; a zero-size terminal
    /// is [`screen`]'s 80-column fallback, measured against bash. The caller passes
    /// it as data (task #646: [`crate::winsize`] owns the syscall and the cache), and
    /// a change to it makes the next redraw a full repaint.
    pub(crate) fn set_screen_width(&mut self, columns: u16) {
        self.screen_width = screen::usable_width(columns);
    }

    /// The first draw: the prompt's bytes verbatim, then the buffer's (nothing
    /// yet), then the cursor — so an empty buffer costs no movement.
    pub(crate) fn prompt(&self) -> &[u8] {
        &self.prompt
    }

    pub(crate) fn first_draw(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        redraw::first_draw_into(
            &mut self.shown,
            &self.prompt,
            self.prompt_width,
            &mut self.buffer,
            self.screen_width,
            &mut out,
        );
        out
    }

    /// One key in, the bytes it leaves for the terminal out, and the answers the
    /// caller acts on: the accepted line, the end of input, and the interrupt flag
    /// (#645). [`policy`] answers the byte-value keys it owns and delegates every other
    /// action to [`edit`]; the bytes an action adds itself come **first**, then the
    /// redraw: an insert needs none of its own, because the redraw already reports it,
    /// and only the completion's list arm and the clear leave any.
    pub(crate) fn handle(&mut self, key: Key) -> Outcome {
        let action = self.vi_action(key);
        let mut outcome = self.policy(action, key);
        redraw::step_into(
            &mut self.shown,
            &self.prompt,
            self.prompt_width,
            &mut self.buffer,
            self.screen_width,
            &mut outcome.bytes,
        );
        outcome
    }
}

#[cfg(test)]
mod tests;
