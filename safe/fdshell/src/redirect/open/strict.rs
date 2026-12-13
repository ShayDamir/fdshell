//! The strict-mode arms of redirect opening (README "Strict mode").
//!
//! Strict mode gives redirects the same capability model as the `*at`
//! builtins: every target is opened through the strict resolution base —
//! the user's pin (`shopt -s strict --dirfd %X`) or, with no pin, the
//! shell's pinned `%CWD` fd — and an absolute target (filesystem-root
//! resolution) is banned. Non-strict redirect opening (redirect/open.rs) is
//! byte-for-byte unchanged.

// mutants: -C --lib -C --test -C strict -- -E 'test(/^redirect::open::/) | binary(strict)'

mod openat;

use crate::error::redirect::OpenRedirectError;
use crate::redirect::RedirectDef;
use crate::state::ShellState;
use error_stack::{Report, ResultExt};
use sys::LocalFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The strict resolution base dirfd clone every target opens through: the
/// user's pin (`shopt -s strict --dirfd %X`, frozen — `cd` cannot move it) or,
/// with no pin, the pinned `%CWD` fd (which follows `cd`); `None` for
/// non-strict (the process-CWD `open()` calls, unchanged) and for the
/// defensive case of an unseeded `%CWD` (startup is the only producer).
pub(super) fn strict_base(
    cell: &ForkCell<ShellState>,
    strict: bool,
) -> Result<Option<LocalFd>, Report<OpenRedirectError>> {
    if !strict {
        return Ok(None);
    }
    let state = cell.borrow().change_context(OpenRedirectError::Never)?;
    state
        .strict_base_fd()
        .map(|fd| fd.try_clone().change_context(OpenRedirectError::Open))
        .transpose()
}

/// One path def under strict: open the **already resolved** name (the caller's
/// `target::resolve` pass — expand, glob, strict ban on every expanded field)
/// rooted at the strict base `base`, clone it above every redirect target of the
/// command (a `dup2` of another redirect must never clobber the open fd and then
/// have this descriptor's drop close the target).
pub(super) fn target(
    def: &RedirectDef,
    target_name: &ShortCStr,
    base: &LocalFd,
    min_fd: i32,
    noclobber: bool,
) -> Result<LocalFd, Report<OpenRedirectError>> {
    let name = target_name.export();
    let noclobber_flag = noclobber && def.write_flag();
    let opened = match noclobber_flag {
        true => openat::noclobber_open(def, &name, target_name, base),
        false => openat::open(&name, target_name, &openat::open_how(def), base),
    }?;
    let rehomed = opened
        .try_clone_above(min_fd)
        .change_context(OpenRedirectError::Open)?;
    drop(opened);
    Ok(rehomed)
}
