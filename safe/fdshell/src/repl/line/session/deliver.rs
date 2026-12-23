// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The editor's side of one prompt (task #643, the plan's §4.2): the feed — **one byte
//! at a time** — and every key the decoder decided goes through the editor, and the
//! bytes it produced go to the wire — the editor owns the echo now, because raw mode
//! took the kernel's. An accept-line
//! emits no bytes of its own (task #642 pinned that), so the newline on the wire is
//! the **session's** byte: one `\n`, rendered as CRLF by the terminal's `ONLCR`, which
//! the editor's raw mode deliberately leaves alone — the same bytes the kernel used to
//! produce, now produced by the shell.
//!
//! The accept then restores the termios *before the line is handed on* and puts back
//! what the line did not take, so the two join rules of task #630 hold across an accept
//! in the middle of a chunk and nothing rests in the decoder at the yield point. The
//! cap rule is the reader's own `append_capped`, applied after the restore.
//!
//! Three keys end a prompt on their own terms, and all three are the map's bindings: the accept
//! (`C-m`/`C-j`, #642), Ctrl+`D` on an **empty** line (#643) and Ctrl+`C` (#645) — the editor
//! decides the emptiness and the flag, the session decides the EOF and the interrupt (in
//! [`crate::repl::line::session::eof`] and [`crate::repl::line::session::interrupt`]). Everything
//! else the map leaves unbound inserts or does nothing, and the loop keeps sourcing. A mode
//! change (#775) ends nothing: the editor reports it on the outcome and `deliver` writes it
//! back through the `set_mode` seam before the outcome's bytes go out, so the next prompt
//! starts in the mode this one ended in.

use alloc::slice;

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::reader::cap::append_capped;
use crate::repl::line::session::Run;
use crate::repl::line::session::eof;
use crate::repl::line::session::interrupt;

/// What one step of the loop ends with: `Keep` is "nothing decided an exit, source
/// again", the other three are the prompt's exits — the answer each hands on is
/// `read_line`'s contract.
pub(crate) enum Ended {
    /// Keep sourcing: no exit yet.
    Keep,
    /// A line is in the accumulator: `read_line` answers `true`.
    Line,
    /// The interrupt (task #645): the prompt is over and the line it hands on is **empty** —
    /// bash abandons the typed text and re-prompts, so `read_line` answers `true` with nothing in
    /// the accumulator and `read_input` prompts again. Nothing was appended, so no cap question
    /// arises.
    Interrupted,
    /// End of input: `read_line` answers `false`, and runs its own `ignoreeof` rule in
    /// the restored mode.
    Eof,
}

impl Ended {
    /// How the loop reads one answer: `Some` is an exit to hand back, `None` is
    /// "keep sourcing".
    pub(crate) fn exit(self) -> Option<Self> {
        match self {
            Self::Keep => None,
            other => Some(other),
        }
    }
}

impl Run<'_> {
    /// Feed one chunk **one byte at a time**: a feed cut short stays pending, so the
    /// bytes a line did not take are still bytes for the buffer that will hold them
    /// (task #630's rule two, and the decoder's pending state across pushes is what
    /// assembles a sequence split across two reads — task #641 built both halves).
    pub(crate) fn feed(&mut self, chunk: &[u8]) -> Result<Ended, Report<AppError>> {
        for (i, byte) in chunk.iter().enumerate() {
            self.decoder.push(slice::from_ref(byte), &mut self.keys);
            if let Some(ended) = deliver(self)?.exit() {
                (self.seams.put_back)(chunk.split_at(i + 1).1)?;
                return Ok(ended);
            }
        }
        Ok(Ended::Keep)
    }
}

pub(crate) fn deliver(run: &mut Run<'_>) -> Result<Ended, Report<AppError>> {
    for key in core::mem::take(&mut run.keys) {
        let outcome = run.editor.handle(key);
        if let Some(mode) = outcome.mode {
            (run.seams.set_mode)(mode)?;
        }
        if !outcome.bytes.is_empty() {
            (run.seams.write)(&outcome.bytes)?;
        }
        if outcome.eof {
            return eof::exit(run);
        }
        if outcome.interrupted {
            return interrupt::answer(run);
        }
        if let Some(line) = outcome.accepted {
            accept(run, &line)?;
            return Ok(Ended::Line);
        }
    }
    Ok(Ended::Keep)
}

/// The accept, in the order the rules need: the session's own newline on the wire
/// while raw mode still owns the screen, the restore, the bytes the line did not take
/// back to the buffer, and only then the line under the cap rule.
fn accept(run: &mut Run<'_>, line: &[u8]) -> Result<(), Report<AppError>> {
    (run.seams.write)(b"\n")?;
    run.restore()?;
    let rest = run.decoder.take_pending();
    (run.seams.put_back)(&rest)?;
    append_capped(run.buf, line, run.limit)
}
