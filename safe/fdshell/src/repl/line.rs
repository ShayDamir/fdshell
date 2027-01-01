// mutants: --include-test fdshell --include-test repl --include-test ignoreeof

//! Reading one line from the REPL's stdin, with the `ignoreeof` EOF policy.

mod editor;
pub(crate) mod keymap;
mod keys;
mod reader;
mod session;

pub(crate) use reader::LineReader;

use alloc::rc::Rc;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::completion::companion::CompanionHandle;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// Write `prompt`, then read one line from `sys::IN` into `buf` (up to, not
/// including, the terminating `\n`). Returns whether the REPL should keep
/// reading: `true` on a line, or on EOF with `ignoreeof` on in an
/// interactive (terminal) loop; `false` on EOF with `ignoreeof` off, and on
/// EOF with it on over a pipe (the hint is printed either way). Fails with
/// [`AppError::LineTooLarge`] once `buf` would grow past `limit` bytes; the
/// caller reuses `buf` across the continuation loop, so the cap also bounds
/// the whole accumulated multi-line construct.
///
/// A `false` does **not** mean the buffer is empty (task #807): an unterminated
/// last line stays in `buf` for the caller to run — the answer is two facts, the
/// input ended *and* the buffer may hold a line.
///
/// On a terminal the prompt session takes the line (task #643): raw mode for the
/// duration of this prompt, the editor's echo, the accept newline, the poll policy,
/// and the termios snapshot written back **before the line is handed here** — so no
/// child and no hook ever inherits raw mode. Off a terminal nothing changes, byte for
/// byte: `prompt_width` is the width of a prompt that is empty there, so it is 0 and
/// the canonical reader below is the whole path.
pub(crate) fn read_line(
    cell: &ForkCell<ShellState>,
    buf: &mut Vec<u8>,
    prompt: Vec<u8>,
    prompt_width: usize,
    limit: usize,
    input: &mut LineReader,
    handle: Rc<CompanionHandle>,
) -> Result<bool, Report<AppError>> {
    let line = if is_tty(cell)? {
        session::tty::prompt_session(cell, input, prompt, prompt_width, buf, limit, handle)?
    } else {
        sys::OUT.write_all(&prompt).change_context(AppError::Read)?;
        input.read_into(cell, buf, limit)?
    };
    if line {
        Ok(true)
    } else {
        // End of input on either path, and the `ignoreeof` rule runs in the mode the
        // shell found: the session has written its snapshot back before answering (the
        // hint is printed cooked, and no child inherits raw mode).
        eof_continues(cell)
    }
}

/// The cached interactive flag chooses the path (the prompt layer's existing gate and
/// the LESSONS caching rule behind it); the session's own termios question is what
/// decides the case where stdin was re-pointed under the flag (`exec 0<file`). The
/// borrow ends inside this call, before the session's syscalls (LESSONS: never hold a
/// `Ref` across a syscall).
fn is_tty(cell: &ForkCell<ShellState>) -> Result<bool, Report<AppError>> {
    let state = cell.borrow().change_context(AppError::Borrow)?;
    Ok(state.interactive)
}

/// End of input: with `ignoreeof` on, hint how to leave, and keep the shell
/// alive only in the interactive (terminal) loop — a pipe's EOF is sticky, so
/// continuing there livelocks. Otherwise exit (bash, task #291).
pub(crate) fn eof_continues(cell: &ForkCell<ShellState>) -> Result<bool, Report<AppError>> {
    let (ignoreeof, interactive) = {
        let state = cell.borrow().change_context(AppError::Borrow)?;
        (
            state.option_on(crate::options::IGNOREEOF),
            state.interactive,
        )
    };
    if !ignoreeof {
        return Ok(false);
    }
    // The shared `Ref` above is dropped: `write_all` is a syscall.
    sys::OUT
        .write_all(b"use `exit' to leave\n")
        .change_context(AppError::Read)?;
    Ok(interactive)
}

#[cfg(test)]
mod tests;
