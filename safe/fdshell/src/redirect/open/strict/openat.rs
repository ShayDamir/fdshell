//! The `openat2` plumbing behind a strict-mode redirect open: the `open_how`
//! the direction asks for (every open carries `RESOLVE_NO_SYMLINKS`), the open
//! through the strict base fd, and the noclobber open. The classification
//! itself is `redirect/open/noclobber.rs`; the entry points stay in
//! `strict.rs`.

// mutants: --include-test fdshell --include-test strict

use crate::error::redirect::OpenRedirectError;
use crate::redirect::open::noclobber;
use crate::redirect::{RedirectDef, RedirectDirection};
use error_stack::Report;
use sys::AtFd;
use sys::ExportedCStr;
use sys::LocalFd;
use sys::ShortCStr;
use sys::SyscallError;
use sys::fcntl::O_CREAT;
use sys::openat2::OpenHow;

/// The `openat2` form of a redirect open: the direction's flags, the `O_CREAT`
/// mode `open()` passes (`0o666`, masked by the umask), and
/// `RESOLVE_NO_SYMLINKS` — this module is strict-only, so every open it builds
/// carries the resolve flag: a symlink component is rejected (`ELOOP`) instead
/// of followed across the base (README "Strict mode").
pub(super) fn open_how(def: &RedirectDef) -> OpenHow {
    let flags = def.direction.open_flags();
    let mode = i32::from(flags & O_CREAT != 0) * 0o666;
    let mut how = OpenHow::new(flags as u64, mode as u64);
    how.resolve = sys::openat2::RESOLVE_NO_SYMLINKS;
    how
}

/// The strict redirect open: `openat2` on the strict base fd, with the
/// direction's flags and the `O_CREAT` mode `open()` passes (`O_CLOEXEC` is
/// forced by `sys`). Non-strict opens from the process CWD
/// (redirect/open/cwd.rs). Under the resolve flag an `ELOOP` can only mean "a
/// symlink was in the path", so it is the strict violation and gets its own
/// variant; every other errno keeps the named `OpenTarget` context.
pub(super) fn open(
    name: &ExportedCStr,
    path: &ShortCStr,
    how: &OpenHow,
    base: &LocalFd,
) -> Result<LocalFd, Report<OpenRedirectError>> {
    match sys::openat2::openat2(AtFd::from(base), name, how) {
        Ok(fd) => Ok(fd),
        Err(e) if e.errno() == sys::errno::ELOOP => {
            Err(OpenRedirectError::StrictSymlinkTarget { name: path.clone() }.into())
        }
        Err(e) => {
            Err(Report::new(e).change_context(OpenRedirectError::OpenTarget { name: path.clone() }))
        }
    }
}

/// The `noclobber` open through the pinned dirfd: an exclusive create first,
/// and on `EEXIST` a second open with the direction's flags minus `O_EXCL`,
/// `O_TRUNC` and `O_CREAT`, classified by `fstat` on the opened fd
/// (redirect/open/noclobber.rs). The refusal names the **expanded** target
/// (bash: `set -C; n=f; echo hi > $n` → `f: cannot overwrite`). Both attempts
/// carry `RESOLVE_NO_SYMLINKS`, so a symlink target answers `ELOOP` and the
/// strict violation at either attempt — a dangling link included.
pub(super) fn noclobber_open(
    def: &RedirectDef,
    name: &ExportedCStr,
    path: &ShortCStr,
    base: &LocalFd,
) -> Result<LocalFd, Report<OpenRedirectError>> {
    let mut how = OpenHow::new(RedirectDirection::noclobber_flags() as u64, 0o666);
    // gamma-equivalent: stmt.delete_assign on `how.resolve = sys::openat2::RESOLVE_NO_SYMLINKS` -> ``; invariant: without the flag the exclusive attempt answers EEXIST for a link itself, and the second attempt re-checks with RESOLVE_NO_SYMLINKS, so the strict violation still answers; re-derive when: the reason's invariant stops holding
    // #[gamma::skip(stmt.delete_assign, reason = "without the flag the exclusive attempt answers EEXIST for a link itself, and the second attempt re-checks with RESOLVE_NO_SYMLINKS, so the strict violation still answers", tag = "equivalent")]
    how.resolve = sys::openat2::RESOLVE_NO_SYMLINKS;
    match open(name, path, &how, base) {
        Ok(fd) => Ok(fd),
        Err(report) => match report.downcast_ref::<SyscallError>() {
            // gamma-equivalent: match_guard.always_true on `e.errno() == sys::errno::EEXIST` -> `true`; invariant: the second attempt re-issues the same open through open(), so every non-EEXIST errno re-answers identically (ELOOP as the strict violation, ENOENT as OpenTarget); re-derive when: the reason's invariant stops holding
            // #[gamma::skip(match_guard.always_true, reason = "the second attempt re-issues the same open through open(), so every non-EEXIST errno re-answers identically (ELOOP as the strict violation, ENOENT as OpenTarget)", tag = "equivalent")]
            Some(e) if e.errno() == sys::errno::EEXIST => {
                let mut how = OpenHow::new(def.direction.noclobber_existing_flags() as u64, 0);
                how.resolve = sys::openat2::RESOLVE_NO_SYMLINKS;
                let fd = open(name, path, &how, base)?;
                noclobber::classify(fd, path.clone())
            }
            Some(_) | None => Err(report),
        },
    }
}
