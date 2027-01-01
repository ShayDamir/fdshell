use alloc::rc::Rc;
use alloc::vec::Vec;
use error_stack::Report;

use crate::app::AppError;
use crate::cmd_subst::MAX_CAPTURED;
use crate::completion::companion::CompanionHandle;
use crate::repl::complete;
use crate::repl::line::{self, LineReader};
use crate::repl::prompt;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

const CONTINUATION_PROMPT: &[u8] = b"> ";

/// Buffer incomplete input (open blocks, unterminated heredocs, trailing
/// operators, unbalanced quotes) until it forms a complete construct. On EOF
/// with `ignoreeof` off, stop and execute what we have (bash: incomplete
/// input at EOF runs and reports the parse error); with `ignoreeof` on, a
/// terminal keeps the shell alive and a pipe ends the input (task #291).
pub(super) fn read_continuation(
    cell: &ForkCell<ShellState>,
    buf: &mut Vec<u8>,
    input: &mut LineReader,
    handle: Rc<CompanionHandle>,
) -> Result<(), Report<AppError>> {
    if complete::is_complete(buf) {
        return Ok(());
    }
    // Heredoc-only incompleteness is served from the pending delimiters:
    // one `advance` per appended line instead of a full rescan. `read_pending`
    // answers `true` when it finished (EOF, or the final full check
    // confirmed); on a defensive final-check miss it answers `false` and the
    // ordinary loop below re-answers from scratch (task #835).
    if let Some(mut pending) = complete::pending_heredocs(buf)
        && read_pending(cell, buf, input, &mut pending, handle.clone())?
    {
        return Ok(());
    }
    while !complete::is_complete(buf) {
        if !read_one_continuation_line(cell, buf, input, handle.clone())? {
            break;
        }
    }
    Ok(())
}

/// The heredoc fast path: read lines until every pending delimiter has
/// arrived, then one final full `is_complete` check decides. EOF breaks
/// exactly as the ordinary loop's does — the #291/#807 behaviour is
/// untouched.
fn read_pending(
    cell: &ForkCell<ShellState>,
    buf: &mut Vec<u8>,
    input: &mut LineReader,
    pending: &mut complete::Pending,
    handle: Rc<CompanionHandle>,
) -> Result<bool, Report<AppError>> {
    loop {
        if !read_one_continuation_line(cell, buf, input, handle.clone())? {
            return Ok(true);
        }
        if pending.advance(buf) {
            return Ok(complete::is_complete(buf));
        }
    }
}

/// One continuation line: the separating newline, the PS2 prompt, and the
/// read. `false` is end of input.
fn read_one_continuation_line(
    cell: &ForkCell<ShellState>,
    buf: &mut Vec<u8>,
    input: &mut LineReader,
    handle: Rc<CompanionHandle>,
) -> Result<bool, Report<AppError>> {
    buf.push(b'\n');
    let prompt = prompt::sized::resolve(cell, &ShortCStr::from(c"PS2"), CONTINUATION_PROMPT)?;
    let width = prompt.width;
    line::read_line(cell, buf, prompt.bytes, width, MAX_CAPTURED, input, handle)
}
