// mutants: --include-test fdshell --include-test read --include-test trap

//! One line from stdin, for the `select` loop (task #870): the stdin-only
//! half of [`super::io::read_line`] with no flags — the putback buffer is
//! drained first, a non-raw `Line` accumulates (backslash-newline
//! continuation honoured, as `read` without `-r`), and the tail past the
//! first line goes back for the next iteration and for a following `read`.
//! `select` reuses the `read` machinery instead of a second chunk loop
//! (LESSONS: "Two near-duplicate read loops diverge silently"; "A chunked
//! reader that can stop mid-chunk needs a putback buffer").

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::Report;
use sys::fork_cell::ForkCell;

use super::flags::SourceFd;
use super::line::{Line, LineEnd};
use super::putback::{put_back, take_pending};
use super::read_from_fd::read_line_from_fd;

pub(crate) fn read_stdin_line(
    cell: &ForkCell<ShellState>,
) -> Result<(Vec<u8>, LineEnd), Report<CmdError>> {
    let source = SourceFd::Stdin;
    let mut pending = take_pending(cell, &source, None)?;
    let mut line = Line::new(Some(b"\n"), false, None);
    read_line_from_fd(|buf: &mut [u8]| sys::IN.read(buf), &mut pending, &mut line)?;
    put_back(cell, &source, None, pending)?;
    let end = line.end();
    Ok((line.buf, end))
}

#[cfg(test)]
mod tests;
