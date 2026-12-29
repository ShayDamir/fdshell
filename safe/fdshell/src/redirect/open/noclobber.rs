//! The `noclobber` classification shared by both redirect-open routes
//! (`cwd.rs` and `strict.rs`) and the magic-word resolver
//! (`redirect/resolve/fd_path.rs`): **refuse only a regular file**, and judge
//! it on the **opened fd**, never on the path (LESSONS: "The noclobber check
//! rides the opened fd").
//!
//! The scheme is two attempts. First an exclusive create
//! (`O_WRONLY|O_CREAT|O_EXCL`, mode `0o666`): success is a fresh file, done
//! atomically. On `EEXIST` the target exists in some form, so it is opened
//! again with the direction's flags **minus `O_EXCL`, `O_TRUNC` and
//! `O_CREAT`** and [`classify`] `fstat`s the opened fd: a regular file is
//! dropped and refused, a non-regular one is kept. Dropping `O_TRUNC` is the
//! safety core — a path swap between the attempts can change *which* file is
//! opened, but no regular file is ever truncated or written before its
//! refusal, and dropping `O_CREAT` makes a dangling symlink answer the
//! kernel's `ENOENT` instead of creating its target and refusing after the
//! fact. bash's measured rows (2026-11-10, bash 5.3.9) hold: regular file
//! and a symlink to one refuse; `/dev/null`, a pipe via `/dev/fd/N` and a
//! nonexistent target open; a FIFO open blocks without a reader; a directory
//! answers `Is a directory`; a socket answers `No such device or address`.
//! A dangling symlink is pinned deliberately differently from bash (bash
//! refuses via its exclusive arm): non-strict, the second attempt follows
//! the link and answers `ENOENT` under a frame naming the target; strict,
//! `RESOLVE_NO_SYMLINKS` answers `ELOOP` and the strict violation. Nothing
//! is created either way.
//!
//! The kernel is not lenient here (measured 2026-11-10): `O_WRONLY|O_CREAT|
//! O_EXCL|O_TRUNC` answers `EEXIST` for a pipe, a character device, a FIFO,
//! a socket and a directory alike, so the refusal cannot live in the open's
//! errno — fdshell classifies the opened fd, exactly where bash's `stat`
//! used to sit.

// mutants: --include-test fdshell --include-test strict

use crate::error::redirect::OpenRedirectError;
use error_stack::Report;
use sys::stat::{S_IFMT, S_IFREG};
use sys::{LocalFd, ShortCStr};

/// Classify an already-opened `noclobber` target by its `fstat`: a regular
/// file is dropped (the `LocalFd` drop closes it) and refused with the
/// expanded target named; every other type is kept. An `fstat` failure
/// answers `OpenTarget` with the errno attached, naming the target.
pub(crate) fn classify(fd: LocalFd, name: ShortCStr) -> Result<LocalFd, Report<OpenRedirectError>> {
    match fd.fstat() {
        Ok(st) if st.mode & S_IFMT == S_IFREG => Err(OpenRedirectError::Noclobber { name }.into()),
        Ok(_) => Ok(fd),
        Err(e) => Err(Report::new(OpenRedirectError::OpenTarget { name }).attach(e)),
    }
}

#[cfg(test)]
mod tests;
