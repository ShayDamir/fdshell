// mutants: -C --lib -C --test -C repl -C --test -C read -- -E 'test(/^repl::/) | binary(repl) | binary(read)'

//! The buffered chunk reader behind `read_line`: 4 KiB reads and the capped
//! accumulation of one line's bytes. On a stdin-fed session it shares the
//! stdin buffer with the `read` builtin (task #630) through the two rules in
//! [`shared`]: consult the buffer before any syscall, and yield what a line
//! did not take to it.

pub(crate) mod cap;
pub(crate) mod shared;

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

use cap::append_capped;
use shared::{drain_shared, put_back_shared, take_shared};

/// Buffered stdin shared across `read_line` calls and, since task #630, with
/// the `read` builtin's buffer through `shared`: a 4 KiB chunk can span two
/// lines, and bytes after a `\n` belong to the next line — a pipe has no
/// pushback, so the shared buffer, not this reader, is what persists across
/// calls (the chunk is refilled from its head every time). Byte-at-a-time
/// reads cost one syscall per byte — ~5 s for a 64 MiB line on a fast host,
/// past the nextest slow-timeout on slow ones.
pub(crate) struct LineReader {
    chunk: [u8; 4096],
    pos: usize,
    len: usize,
}

impl LineReader {
    pub(crate) fn new() -> Self {
        Self {
            chunk: [0; 4096],
            pos: 0,
            len: 0,
        }
    }

    /// Refill the chunk from stdin and answer what the read gave: the byte count is the
    /// builtin's own `read_into`'s business (it keeps its own report for a failed errno —
    /// task #585's per-site rule), while the prompt session's road reads at
    /// [`LineReader::chunk`], where the interruption has an answer of its own (task #645).
    fn fill(&mut self) -> Result<usize, Report<AppError>> {
        sys::IN.read(&mut self.chunk).change_context(AppError::Read)
    }

    /// The unconsumed part of the chunk; `pos..len` is kept in range, so
    /// `None` is an internal invariant breach.
    fn avail(&self) -> Result<&[u8], Report<AppError>> {
        self.chunk
            .get(self.pos..self.len)
            .ok_or_else(|| Report::new(AppError::Never))
    }

    /// Advance the position past `n` consumed bytes — within one `read_into`
    /// call only (task #630): what the line does not take goes to the shared
    /// buffer, never to a resting position in this reader.
    fn consume(&mut self, n: usize) {
        self.pos += n;
    }

    /// One chunk for the prompt session (task #643): the shared buffer's answer
    /// first — rule one, the buffer answers before any syscall — and otherwise
    /// exactly one `read(2)`, so an empty answer is end of input, the only EOF
    /// the session sees. What the session hands back goes to the shared buffer
    /// through [`shared::put_back_shared`], never to a resting position here.
    ///
    /// The interruption is stated by this site, as task #585's rule demands (task #645 states
    /// it here): a handled `SIGINT` answers `EINTR` — no `SA_RESTART` — and the answer is the
    /// prompt policy and then the read again, so the prompt survives it (bash measures the
    /// caret, the newline, the trap action and the shell alive — the pin is the pty row whose
    /// bounded event is that action). Every other errno keeps this site's own report.
    pub(crate) fn chunk(
        &mut self,
        cell: &ForkCell<ShellState>,
    ) -> Result<Option<Vec<u8>>, Report<AppError>> {
        let shared = take_shared(cell)?;
        if !shared.is_empty() {
            return Ok(Some(shared));
        }
        loop {
            match sys::IN.read(&mut self.chunk) {
                Ok(0) => return Ok(None),
                Ok(n) => {
                    self.pos = 0;
                    self.len = n;
                    let taken = self.chunk.get(..self.len).ok_or(AppError::Never)?;
                    return Ok(Some(taken.to_vec()));
                }
                Err(err) if matches!(err.errno(), sys::errno::EINTR) => {
                    crate::interrupt::at_prompt(cell)?
                }
                Err(err) => return Err(Report::new(err).change_context(AppError::Read)),
            }
        }
    }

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
