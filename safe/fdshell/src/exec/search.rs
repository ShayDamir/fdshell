// mutants: -C --lib -C --test -C strict -- -E 'test(/^exec::search::/) | binary(strict)'

mod path;
mod stdpath;

use error_stack::{Report, bail};
use sys::fcntl::O_PATH;
use sys::openat2::OpenHow;
use sys::{AtFd, LocalFd, ShortCStr};

use crate::error::child_process::ChildProcessError;
use crate::state::ShellState;

use path::search_path_str;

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

/// The pinned table entry, if strict allows it and it opens. A pin that no
/// longer exists returns `None` and the caller falls back to the PATH search
/// (self-heal).
fn pinned_path(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<Option<ShortCStr>, Report<ChildProcessError>> {
    let strict = state.strict();
    let Some(pinned) = state.hash_table.get(bin).cloned() else {
        return Ok(None);
    };
    if strict && pinned.starts_with(b"/") {
        bail!(ChildProcessError::StrictPath(pinned));
    }
    let opens = open_checked(&pinned, strict, state.strict_base_fd()).is_ok();
    Ok(opens.then(|| pinned.clone()))
}

/// The path `bin` would exec, honoring the hash table: a bare name with a
/// table entry opens the pinned path; a pin that no longer exists falls back
/// to the PATH search (self-heal). Names containing `/` bypass the table.
/// Strict bans an absolute program word, an absolute pinned path and an
/// absolute PATH entry; relative lookups resolve against the `cwd` base fd.
pub fn resolve_path_str(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<ShortCStr, Report<ChildProcessError>> {
    let strict = state.strict();
    if bin.contains(b'/') {
        open_checked(bin, strict, state.strict_base_fd())?;
        return Ok(bin.clone());
    }
    if let Some(pinned) = pinned_path(bin, state)? {
        return Ok(pinned);
    }
    search_path_str(bin, state)
}

pub fn resolve_path(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<LocalFd, Report<ChildProcessError>> {
    open_checked(
        &resolve_path_str(bin, state)?,
        state.strict(),
        state.strict_base_fd(),
    )
}

#[cfg(test)]
mod tests;
