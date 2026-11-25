// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The degrade (task #643, the plan's §4.8): the case where the terminal mode is
//! **not** the prompt's to take — stdin was re-pointed under the cached interactive
//! flag (`exec 0<file`), so the termios question answers a failure. The canonical
//! read is that path: no raw mode, no redraw, the prompt's bytes written as they are,
//! and the two join rules of task #630 exactly as `reader.rs` applies them — the
//! shared buffer answers before any syscall (the read seam *is* that rule), and what
//! the line did not take from a chunk goes back to it.
//!
//! Nothing is restored on this path because nothing was taken. The report that decided
//! the path is spent on the choice itself, which is the documented handling
//! (STYLE §4.4, the `ps0.rs::display` precedent for a failure that is *acted on*).

use error_stack::Report;

use crate::app::AppError;
use crate::repl::line::reader::cap::append_capped;
use crate::repl::line::session::Run;
use crate::repl::line::session::deliver::Ended;

pub(crate) fn degrade(
    run: &mut Run<'_>,
    prompt: &[u8],
    reason: Report<AppError>,
) -> Result<Ended, Report<AppError>> {
    let _ = reason;
    (run.seams.write)(prompt)?;
    loop {
        let Some(chunk) = (run.seams.read)()? else {
            return Ok(Ended::Eof);
        };
        match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => {
                let head = chunk.get(..i).ok_or(AppError::Never)?;
                append_capped(run.buf, head, run.limit)?;
                let tail = chunk.get(i + 1..).ok_or(AppError::Never)?;
                (run.seams.put_back)(tail)?;
                return Ok(Ended::Line);
            }
            None => append_capped(run.buf, &chunk, run.limit)?,
        }
    }
}
