// mutants: -C --lib -C --test -C colon -C --test -C xtrace -- -E 'test(/^intercept::colon::/) | binary(colon) | binary(xtrace)'

//! `:` — the null utility: it consumes its arguments and returns 0, so the
//! `: "${var:=d}"` and `: <<EOF` idioms work.
//!
//! POSIX puts expansion **before** the utility, and bash follows it: `:`'s words
//! are ordinary words, run through the argument pipeline like `cd`'s (LESSONS
//! "A parent-side intercept's words are a substitution surface"). Nothing is done
//! with the fields — the utility's whole job is the expansion and the redirects,
//! which `redirect::Scope` in `run/parent.rs` applies, so `: > file` creates the
//! file — and the field list travels back to the frame so `$_` is the last
//! **expanded** word, as bash leaves it. The pipeline runs on the parent side, so
//! a `:=` word writes straight into the shell's own store (task #153) — the idiom
//! `: "${var:=default}"` is exactly that write, seen by the next command.
//!
//! Captures stay rejected, as for every intercept: a capture needs a forked child
//! to send the fd over the shell socket, and `:` never forks.

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::state::ShellState;

pub(crate) fn run_colon(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::check_captures_traced(line, ":", &cmdline.captures, cmdline, cell)?;
    // The expansion re-borrows the `ForkCell` (`$( … )` forks, IFS, `%fd`), so it
    // runs **before** the state borrow, never across it.
    let fields = crate::substitute::substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    crate::xtrace::trace(b":", &fields, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    state.set_last_exit(0);
    Ok(Some(fields))
}

#[cfg(test)]
mod tests;
