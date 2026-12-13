// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

mod cwd;
mod dupword;
mod file;
mod noclobber;
mod strict;
mod target;

use super::{MIN_SHELL_FD, RedirectDef};
use crate::error::redirect::OpenRedirectError;
use crate::redirect::OpenedTarget;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use hashbrown::HashMap;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

pub fn open_redirect_files(
    redirects: &[RedirectDef],
    cell: &ForkCell<ShellState>,
) -> Result<Vec<OpenedTarget>, Report<OpenRedirectError>> {
    // The options and the pinned `%CWD` fd are read in block-scoped borrows:
    // the target glob re-borrows the cell per redirect target (RefCell,
    // LESSONS.md). Strict opens every target through `%CWD`.
    let strict = {
        let state = cell.borrow().change_context(OpenRedirectError::Never)?;
        state.strict()
    };
    let base = strict::strict_base(cell, strict)?;
    let noclobber = {
        let state = cell.borrow().change_context(OpenRedirectError::Never)?;
        state.option_on(crate::options::NOCLOBBER)
    };
    let min_fd = MIN_SHELL_FD.max(
        RedirectDef::max_target(redirects)
            .checked_add(1)
            .ok_or(OpenRedirectError::FdNumberOutOfRange)?,
    );
    let mut fds = Vec::new();
    // One `%fd` cache per open call: the target word runs through the
    // substitution pipeline, whose `%name` arm looks fds up in a cache exactly
    // as the argument pipeline does (`substitute/words.rs`).
    let mut cache: HashMap<ShortCStr, ExportedFd> = HashMap::new();
    // Every **word**-carrying def gets an entry, `Path` and a `&`-operator's
    // `DupWord` alike, so the resolver reads them in lockstep
    // (`redirect/resolve.rs`).
    for r in redirects {
        if r.source.is_word() {
            fds.push(file::open(
                r,
                &mut cache,
                noclobber,
                base.as_ref(),
                min_fd,
                cell,
            )?);
        }
    }
    Ok(fds)
}

#[cfg(test)]
mod tests;
