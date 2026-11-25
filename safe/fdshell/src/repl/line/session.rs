// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The prompt session (task #643): raw mode, the read loop and the poll policy —
//! three things and nothing else. Raw mode is entered at the start of **one**
//! prompt (the termios snapshot is taken once per prompt) and restored at its end,
//! *before the line is handed to the executor*, and therefore before any child is
//! exec'd: bash's readline does exactly this, so its raw mode is invisible to the
//! commands it runs (LESSONS: "A pty's termios baseline is host state, so pins are deltas against a snapshot").
//! The `PS2` continuation is a prompt of its own, so it gets its own cycle.
//!
//! Raw mode takes the kernel's echo, its EOF and its `SIGINT`/`IXON` events away, so
//! from here on the **shell** produces the echo (the editor's bytes), the accept
//! newline (the session's own byte, rendered into `\r\n` by the terminal's `ONLCR`,
//! which the raw mode leaves alone, so the wire stays what it is today) and the EOF
//! answer (a read that answers nothing, or the **empty line's Ctrl+`D`** — the one
//! Ctrl-key this session binds, because the `ignoreeof` policy is already live and the
//! harnesses that "close stdin" deliver that byte, not an EOF). Ctrl+`C`/`L`/`S`/`Q`
//! stop being kernel events and become bytes the key map answers, and task #645 bound
//! two of them: Ctrl+`L` is the editor's own answer (the clear and the full repaint),
//! Ctrl+`C` is the trap table's decision run by `interrupt.rs` — the caret and the
//! newline the session's own bytes, because raw mode took the kernel's echo. The map's
//! default is insert for what is left (`C-s`/`C-q`: flow control is off in the raw mode),
//! and so is Ctrl+`D` **on a line with text**, whose half of
//! `delete-char-or-eof` is the editor's since #645.
//!
//! The two join rules of task #630 hold across an accept in the middle of a chunk —
//! which is why the feed is **one byte at a time**: every undelivered byte stays a
//! *byte* on its way back to the shared stdin buffer. The poll policy (in `poll.rs`)
//! answers the one question the decoder's `finish()` moment needs, and the degrade
//! (in `canonical.rs`) is the case where the terminal mode is not the prompt's to
//! take. `seams.rs` is the injected vocabulary the rules run on, `tty.rs` wires the
//! real ones, `interrupt.rs` is the session's half of the interrupt (task #645), and
//! `tests.rs` scripts them.
//!
//! The editor asks a **completion provider** when Tab lands, and the provider this
//! session hands it is the seam's null one: Tab asks, gets no candidates, and bash's
//! measured no-op adds no byte. The engine — the word lists, the longest common prefix,
//! `menu-complete` — arrives as another provider under [`crate::completion`], which is
//! the test of the seam, and the session's wiring does not move for it.
//!
//! The prompt-hook seam of epic #199 stays untouched and stays *outside* the session:
//! a `$( … )` in `PS1` — and `PROMPT_COMMAND`, where #199 will put it — runs in the
//! expansion stage, before raw mode is entered, and `PS0` is displayed after the
//! restore, so no hook child ever inherits raw mode. If #199 ever moves a hook
//! *inside* the session, it must restore first (README owns the wording).

mod canonical;
mod deliver;
mod eof;
mod interrupt;
mod poll;
pub(crate) mod seams;
pub(crate) mod tty;

use alloc::boxed::Box;
use alloc::slice;
use alloc::vec::Vec;
use error_stack::Report;

use crate::app::AppError;
use crate::completion::NoWords;
use crate::repl::line::editor::Editor;
use crate::repl::line::editor::screen;
use crate::repl::line::keys::{Decoder, Key};
use crate::repl::line::session::deliver::Ended;
use crate::repl::line::session::seams::{Seams, TermiosOp};

/// One prompt: raw mode in, the line out. `true` is a line in `buf` — including the empty one the
/// interrupt hands on (task #645), which is how bash's "abandon the line and re-prompt" reaches the
/// caller — `false` is end of input, answered after the restore, so `read_line`'s `ignoreeof` hint
/// runs in the mode the shell found.
pub(crate) fn read_line<'a>(
    prompt: &[u8],
    prompt_width: usize,
    buf: &'a mut Vec<u8>,
    limit: usize,
    seams: Seams<'a>,
) -> Result<bool, Report<AppError>> {
    let mut run = Run {
        decoder: Decoder::new(),
        editor: Editor::new(
            prompt.to_vec(),
            prompt_width,
            screen::usable_width(seams.columns),
            Box::new(NoWords),
            seams.history.clone(),
        ),
        buf,
        limit,
        keys: Vec::new(),
        seams,
    };
    let ended = match run.enter() {
        Ok(()) => run.session()?,
        Err(reason) => canonical::degrade(&mut run, prompt, reason)?,
    };
    Ok(matches!(ended, Ended::Line | Ended::Interrupted))
}

/// The running state of one prompt: the decoder, the editor, the accumulator under
/// its cap, the scratch for the keys one step decides, and the seams it acts through.
pub(crate) struct Run<'a> {
    pub(crate) decoder: Decoder,
    pub(crate) editor: Editor,
    pub(crate) buf: &'a mut Vec<u8>,
    pub(crate) limit: usize,
    pub(crate) keys: Vec<Key>,
    pub(crate) seams: Seams<'a>,
}

impl Run<'_> {
    /// The loop, raw mode on: draw the prompt — the editor's first draw, byte for
    /// byte what the canonical path writes for an empty buffer — then source, feed,
    /// decide, source.
    fn session(&mut self) -> Result<Ended, Report<AppError>> {
        let draw = self.editor.first_draw();
        (self.seams.write)(&draw)?;
        loop {
            let Some(chunk) = (self.seams.read)()? else {
                return eof::at_end_of_input(self);
            };
            if let Some(ended) = self.feed(&chunk)?.exit() {
                return Ok(ended);
            }
            if let Some(ended) = poll::decide(self)?.exit() {
                return Ok(ended);
            }
        }
    }

    /// Feed one chunk **one byte at a time**: a feed cut short stays pending, so the
    /// bytes a line did not take are still bytes for the buffer that will hold them
    /// (task #630's rule two, and the decoder's pending state across pushes is what
    /// assembles a sequence split across two reads — task #641 built both halves).
    fn feed(&mut self, chunk: &[u8]) -> Result<Ended, Report<AppError>> {
        for (i, byte) in chunk.iter().enumerate() {
            self.decoder.push(slice::from_ref(byte), &mut self.keys);
            if let Some(ended) = deliver::deliver(self)?.exit() {
                (self.seams.put_back)(chunk.split_at(i + 1).1)?;
                return Ok(ended);
            }
        }
        Ok(Ended::Keep)
    }

    /// Raw mode in: the snapshot first, then the editor's set on top of it — every
    /// other bit keeps the value the snapshot found.
    fn enter(&mut self) -> Result<(), Report<AppError>> {
        (self.seams.termios)(TermiosOp::Save)?;
        (self.seams.termios)(TermiosOp::Enter)
    }

    /// The snapshot written back, on every exit, before the line is handed on.
    pub(crate) fn restore(&mut self) -> Result<(), Report<AppError>> {
        (self.seams.termios)(TermiosOp::Restore)
    }
}

#[cfg(test)]
mod tests;
