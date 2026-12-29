// mutants: --include-test fdshell --include-test strict

mod path;
mod pin;
mod stdpath;

use error_stack::{Report, ResultExt, bail};
use sys::fcntl::O_PATH;
use sys::openat2::OpenHow;
use sys::{AtFd, LocalFd, ShortCStr};

use crate::error::child_process::ChildProcessError;
use crate::state::ShellState;

use path::search_path;
use pin::pinned_path;

pub(crate) use stdpath::resolve_std_path;

/// Resolve `path` (O_PATH), banning an absolute pathname while strict is on.
/// Under strict the open carries `RESOLVE_NO_SYMLINKS`, so an `ELOOP` can only
/// mean "a symlink was in the path": it is the strict violation and gets its
/// own variant, every other errno stays `NotFound` (task #229).
pub(super) fn open_checked(
    pathname: &ShortCStr,
    strict: bool,
    cwd: Option<&LocalFd>,
) -> Result<LocalFd, Report<ChildProcessError>> {
    if strict && pathname.starts_with(b"/") {
        bail!(ChildProcessError::StrictPath(pathname.clone()));
    }
    let mut how = OpenHow::new(O_PATH as u64, 0);
    if strict {
        how.resolve = sys::openat2::RESOLVE_NO_SYMLINKS;
    }
    match sys::openat2::openat2(base(strict, cwd), pathname.export(), &how) {
        Ok(fd) => Ok(fd),
        Err(e) if strict && e.errno() == sys::errno::ELOOP => Err(Report::new(
            ChildProcessError::StrictSymlink(pathname.clone()),
        )),
        Err(e) => Err(Report::new(e).change_context(ChildProcessError::NotFound(pathname.clone()))),
    }
}

/// The PATH-search base: the strict resolution base under strict — the
/// caller's pin (`shopt -s strict --dirfd %X`) or the shell's pinned `%CWD`
/// fd (capability base, follows `cd`) — the process CWD otherwise
/// (non-strict is unchanged).
fn base(strict: bool, cwd: Option<&LocalFd>) -> AtFd<'_> {
    if strict && let Some(fd) = cwd {
        return AtFd::from(fd);
    }
    AtFd::cwd()
}

/// A clone of `fd` above the shell's fd floor (`MIN_SHELL_FD`): a pin fd
/// the forked child inherits must sit out of the range a redirect's
/// dup2/close can name, or the child's `apply_redirects` could clobber
/// the pin before `resolve_path` clones it (task #849).
pub(crate) fn raise_pin_fd(fd: &LocalFd) -> Result<LocalFd, Report<ChildProcessError>> {
    fd.try_clone_above(crate::redirect::MIN_SHELL_FD)
        .change_context(ChildProcessError::ExportFailed)
}

/// The path `bin` would exec, honoring the hash table, with its opened fd:
/// a bare name with an fd pin clones the pin's validated fd; a name-only
/// pin opens the pinned path, and a pin that no longer exists falls back
/// to the PATH search (self-heal, name-only only). Names containing `/`
/// bypass the table. Strict bans an absolute program word, an absolute
/// pinned path and an absolute PATH entry; relative lookups resolve
/// against the `cwd` base fd. The returned fd is the only open — callers
/// exec or keep it directly instead of re-resolving the name (task #847).
pub(crate) fn resolve_with_fd(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<(ShortCStr, LocalFd), Report<ChildProcessError>> {
    if bin.contains(b'/') {
        let fd = open_checked(bin, state.strict(), state.strict_base_fd())?;
        return Ok((bin.clone(), fd));
    }
    if let Some(found) = pinned_path(bin, state)? {
        return Ok(found);
    }
    search_path(bin, state)
}

/// The name `bin` would exec, honoring the hash table. An fd pin reports
/// its stored name with no open at all; a name-only pin verify-opens and
/// falls back to the PATH search, as [`resolve_with_fd`] does.
pub fn resolve_path_str(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<ShortCStr, Report<ChildProcessError>> {
    if let Some(pin) = state.hash_table.get(bin).filter(|pin| pin.fd.is_some()) {
        if state.strict() && pin.path.starts_with(b"/") {
            bail!(ChildProcessError::StrictPath(pin.path.clone()));
        }
        return Ok(pin.path.clone());
    }
    resolve_with_fd(bin, state).map(|(name, _fd)| name)
}

pub fn resolve_path(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<LocalFd, Report<ChildProcessError>> {
    resolve_with_fd(bin, state).map(|(_, fd)| fd)
}

#[cfg(test)]
mod tests;
