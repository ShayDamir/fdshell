// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The editor's side of one prompt (task #643, the plan's §4.2): every key the
//! decoder decided goes through the editor, and the bytes it produced go to the wire —
//! the editor owns the echo now, because raw mode took the kernel's. An accept-line
//! emits no bytes of its own (task #642 pinned that), so the newline on the wire is
//! the **session's** byte: one `\n`, rendered as CRLF by the terminal's `ONLCR`, which
//! the editor's raw mode deliberately leaves alone — the same bytes the kernel used to
//! produce, now produced by the shell.
//!
//! The accept then restores the termios *before the line is handed on* and puts back
//! what the line did not take, so the two join rules of task #630 hold across an accept
//! in the middle of a chunk and nothing rests in the decoder at the yield point. The
//! cap rule is the reader's own `append_capped`, applied after the restore.

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::reader::append_capped;
use crate::repl::line::session::Run;

pub(crate) fn deliver(run: &mut Run<'_>) -> Result<bool, Report<AppError>> {
    for key in core::mem::take(&mut run.keys) {
        let outcome = run.editor.handle(key);
        if !outcome.bytes.is_empty() {
            (run.seams.write)(&outcome.bytes)?;
        }
        if let Some(line) = outcome.accepted {
            return accept(run, &line);
        }
    }
    Ok(false)
}

/// The accept, in the order the rules need: the session's own newline on the wire
/// while raw mode still owns the screen, the restore, the bytes the line did not take
/// back to the buffer, and only then the line under the cap rule.
fn accept(run: &mut Run<'_>, line: &[u8]) -> Result<bool, Report<AppError>> {
    (run.seams.write)(b"\n")?;
    run.restore()?;
    let rest = run.decoder.take_pending();
    (run.seams.put_back)(&rest)?;
    append_capped(run.buf, line, run.limit)?;
    Ok(true)
}
