// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! Heredoc-only continuation state for the REPL: once every incompleteness
//! in the buffer is a missing heredoc delimiter line, the pending delimiters
//! can be carried across continuation reads and only the newly appended
//! lines scanned, instead of re-running [`super::is_complete`] over the
//! whole buffer per line (task #835).
//!
//! The pending list is one ordered queue across all segments: a physical
//! line owns one body stream, handed out in operator order, so a body line
//! matching a later delimiter while an earlier one is still pending is body
//! data, not an arrival. [`Pending::advance`] only ever moves forward: a
//! terminated line that did not match the head delimiter can never match it
//! later, so the scan resumes at the final (unterminated) line — each line
//! is scanned at most twice, once as the final line and once after it gains
//! its newline.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::scan::heredoc::{self, Operator};
use crate::segment::{Segment, scan_segments};

use super::cmd_line_end;

/// Pending heredoc delimiters, in operator order, plus the scan position:
/// the body-stream start until the first delimiter arrives, then the resume
/// index past the last delimiter line found. `initial_len` marks the buffer
/// the pending state was collected from: when the command line had no
/// newline yet, `scan_from` is that buffer's end, and the separator newline
/// `read_continuation` pushes next sits exactly there — `advance` skips it
/// once, or it would read as a spurious blank body line (which an empty
/// delimiter would match at once).
pub(crate) struct Pending {
    queue: VecDeque<Operator>,
    scan_from: usize,
    initial_len: usize,
}

/// The pending delimiters of `buf` when — and only when — incompleteness is
/// solely missing heredoc delimiter lines: no open or mid-run block, no
/// trailing operator, and at least one unterminated heredoc segment. Every
/// other incompleteness answers `None` and the caller's full check answers
/// it, so a wrong classification can only cost a rescan, never a verdict.
pub(crate) fn pending_heredocs(buf: &[u8]) -> Option<Pending> {
    if crate::repl::trailing::trailing_open(buf) {
        return None;
    }
    let mut queue: VecDeque<Operator> = VecDeque::new();
    let mut first: Option<usize> = None;
    let mut seen: Vec<usize> = Vec::new();
    for seg in scan_segments(buf, false) {
        match seg {
            Segment::Block { closed: false, .. }
            | Segment::Block {
                midrun_open: true, ..
            }
            | Segment::Statement {
                midrun_open: true, ..
            } => return None,
            Segment::Block {
                closed: true,
                block_start,
                end_pos,
                ..
            } if heredoc::unterminated(buf, block_start, cmd_line_end(buf, end_pos)) => {
                collect::collect(
                    buf,
                    block_start,
                    cmd_line_end(buf, end_pos),
                    &mut queue,
                    &mut first,
                    &mut seen,
                );
            }
            Segment::Statement { off, .. }
                if heredoc::unterminated(buf, off, cmd_line_end(buf, off)) =>
            {
                collect::collect(
                    buf,
                    off,
                    cmd_line_end(buf, off),
                    &mut queue,
                    &mut first,
                    &mut seen,
                );
            }
            _ => {}
        }
    }
    let first = first?;
    if queue.is_empty() {
        return None;
    }
    Some(Pending {
        queue,
        scan_from: heredoc::line_end_after(buf, first),
        initial_len: buf.len(),
    })
}

mod advance;
mod collect;

#[cfg(test)]
mod tests;
