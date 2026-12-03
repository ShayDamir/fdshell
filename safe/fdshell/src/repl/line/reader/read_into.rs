// mutants: -C --lib -C --test -C repl -C --test -C read -- -E 'test(/^repl::/) | binary(repl) | binary(read)'

//! The line-reading entry point of the buffered reader, on its own so the reader that owns
//! the chunk stays inside the line budget (STYLE §2.2): it is the `read` builtin's road, and
//! the one place where the two join rules of [`super::shared`] run in sequence — drain the
//! shared buffer first, then read chunks, then hand the unfinished part of a syscall chunk
//! back. The reader's own [`super::LineReader::chunk`] keeps the prompt session's side.

use alloc::vec::Vec;
use error_stack::Report;

use crate::app::AppError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use super::LineReader;
use super::cap::append_capped;
use super::shared::{drain_shared, put_back_shared};

impl LineReader {
    /// Read from stdin into `buf` up to, not including, the terminating
    /// `\n`: `true` when a line completed, `false` on end of input. Fails
    /// with [`AppError::LineTooLarge`] once `buf` would grow past `limit`.
    /// The shared buffer answers before any syscall; what a completed line
    /// did not take from a syscall chunk goes back to it, so nothing stays
    /// private here across calls and the builtin's drain-first reader sees
    /// everything.
    pub(crate) fn read_into(
        &mut self,
        cell: &ForkCell<ShellState>,
        buf: &mut Vec<u8>,
        limit: usize,
    ) -> Result<bool, Report<AppError>> {
        if drain_shared(cell, buf, limit)? {
            return Ok(true);
        }
        loop {
            let read = self.fill()?;
            self.pos = 0;
            self.len = read;
            if self.len == 0 {
                return Ok(false);
            }
            let avail = self.avail()?;
            match avail.iter().position(|&b| b == b'\n') {
                Some(i) => {
                    let head = avail.get(..i).ok_or(AppError::Never)?;
                    append_capped(buf, head, limit)?;
                    self.consume(i + 1);
                    let tail = self.avail()?;
                    put_back_shared(cell, tail)?;
                    return Ok(true);
                }
                None => {
                    append_capped(buf, avail, limit)?;
                }
            }
        }
    }
}
