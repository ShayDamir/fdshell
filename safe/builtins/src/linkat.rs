// mutants: --include-test linkat
//! `linkat` builtin: create a hard link. Returns no fd.

use error_stack::{Report, ResultExt};
use sys::{AtFd, ImportedFd, LocalFd};

use crate::error::BuiltinError;

pub mod parse;

pub fn linkat_exec(cfg: &parse::LinkatConfig) -> Result<(), Report<BuiltinError>> {
    let newdirfd = cfg.newdirfd.as_ref().map_or(AtFd::cwd(), ImportedFd::at);
    let reopened = reopen_publish_fd(cfg)?;
    let olddirfd = match &reopened {
        Some(fd) => fd.at(),
        None => cfg.olddirfd.as_ref().map_or(AtFd::cwd(), ImportedFd::at),
    };
    sys::fileat::linkat(olddirfd, cfg.oldpath, newdirfd, cfg.newpath, cfg.flags)
        .change_context(BuiltinError::Syscall)?;
    Ok(())
}

/// Re-opens the `--olddirfd` fd through `/proc/self/fd/N` with `O_PATH`,
/// but only for the `AT_EMPTY_PATH` publish form (empty `oldpath`).
///
/// Measured on kernel 7.4.0 (see LESSONS: "`O_TMPFILE` + `linkat`
/// `AT_EMPTY_PATH` publishes only an fd the caller opened"): `linkat` with
/// `AT_EMPTY_PATH` answers `ENOENT` for an fd inherited across `fork()` or
/// received via `SCM_RIGHTS`, even after `dup()`. Delegated builtins run in
/// forked children and receive fd variables exactly that way, so the
/// inherited fd itself cannot publish. A fresh `O_PATH` open through the
/// magic link is opened by *this* process, and `linkat` accepts it. The
/// re-open is a new open file description: it carries no offset, which is
/// irrelevant for a publish. Contained to the publish form; every other
/// `linkat` call passes the fd through untouched.
fn reopen_publish_fd(cfg: &parse::LinkatConfig) -> Result<Option<LocalFd>, Report<BuiltinError>> {
    if cfg.flags & sys::fcntl::AT_EMPTY_PATH == 0 || !cfg.oldpath.to_bytes().is_empty() {
        return Ok(None);
    }
    let Some(olddirfd) = cfg.olddirfd.as_ref() else {
        return Ok(None);
    };
    // A decimal fd number carries no NUL byte, so the `sys::format!`
    // failure arm is the impossible case (STYLE §4.10).
    let path = sys::format!("/proc/self/fd/{olddirfd}").change_context(BuiltinError::Never)?;
    let fd = sys::openat2::open(path.export(), sys::fcntl::O_PATH)
        .change_context(BuiltinError::Syscall)?;
    Ok(Some(fd))
}
