// mutants: --include-test fdshell --include-test strict

//! The PATH search: the pathname a bare `bin` resolves to.

use error_stack::{Report, bail};
use sys::{LocalFd, ShortCStr};

use crate::error::child_process::ChildProcessError;
use crate::state::ShellState;

use super::open_checked;

/// `dir + "/" + bin`, or `bin` itself when `dir` is `.` (the relative base
/// *is* the working directory — no `./` prefix in a pinned/displayed path).
fn join(dir: &ShortCStr, bin: &ShortCStr) -> ShortCStr {
    if dir.eq_bytes(b".") {
        return bin.clone();
    }
    let slash: ShortCStr = c"/".into();
    ShortCStr::concat(&[dir, &slash, bin])
}

/// One `PATH` entry as a search base: an empty entry is `.` — POSIX's
/// zero-length prefix names the current working directory, and bash treats it
/// so in both modes (task #230).
pub(super) fn entry(dir: ShortCStr) -> ShortCStr {
    if dir.is_empty() {
        return c".".into();
    }
    dir
}

/// The openable pathname built from one PATH entry, opened against the
/// strict resolution base when `strict` (non-strict: the process CWD).
/// The opened fd is the winning open — callers keep it instead of
/// re-resolving the pathname (task #847).
fn search_entry(
    dir: &ShortCStr,
    bin: &ShortCStr,
    strict: bool,
    cwd: Option<&LocalFd>,
) -> Result<(ShortCStr, LocalFd), Report<ChildProcessError>> {
    let pathname = join(dir, bin);
    let fd = open_checked(&pathname, strict, cwd)?;
    Ok((pathname, fd))
}

/// Search a directory list for `bin`: the first entry that yields an openable
/// pathname, returned with its opened fd. Strict bans an absolute `bin`
/// outright and bans an absolute entry the moment the loop reaches it — a
/// root-escaping list fails loudly instead of
/// half-working. The strict-symlink ban **escapes the loop** too: a symlinked
/// program is reported, not silently degraded to `NotFound` (LESSONS: "a ban
/// inside a search loop must escape the loop"); every other open error keeps
/// falling through to the next entry, as today.
pub(super) fn search_path_in(
    bin: &ShortCStr,
    list: &ShortCStr,
    strict: bool,
    cwd: Option<&LocalFd>,
) -> Result<(ShortCStr, LocalFd), Report<ChildProcessError>> {
    // An empty name resolves to no file: `dir/` is openable, so without this
    // the search would "find" a directory and fail later in execveat.
    if bin.is_empty() {
        bail!(ChildProcessError::NotFound(bin.clone()));
    }
    if strict && bin.starts_with(b"/") {
        bail!(ChildProcessError::StrictPath(bin.clone()));
    }
    for dir in list.split(b':').map(entry) {
        if strict && dir.starts_with(b"/") {
            bail!(ChildProcessError::StrictPath(dir));
        }
        match search_entry(&dir, bin, strict, cwd) {
            Ok(found) => return Ok(found),
            Err(report)
                if matches!(
                    report.current_context(),
                    ChildProcessError::StrictSymlink(_)
                ) =>
            {
                return Err(report);
            }
            Err(_) => {}
        }
    }
    bail!(ChildProcessError::NotFound(bin.clone()))
}

/// The `PATH` search: the shell's own list — the variable table, so an in-script
/// assignment, the scoped-prefix form and `export` all reach it (task #738;
/// LESSONS: "The tilde gate is mask-driven; the `HOME` lookup is state-driven" —
/// one fact, one lookup, the same `var_value` read `$PATH` expands through). An
/// **empty** value is one `.` entry: POSIX leaves it implementation-defined,
/// bash searches the working directory, so `PATH=` finds the program beside it in
/// both modes. The built-in fallback stands in for the absent name.
pub(super) fn search_path(
    bin: &ShortCStr,
    state: &ShellState,
) -> Result<(ShortCStr, LocalFd), Report<ChildProcessError>> {
    let name: ShortCStr = c"PATH".into();
    let path = state
        .var_value(&name)
        .unwrap_or_else(|| c"/usr/local/bin:/usr/bin:/bin".into());
    let list = if path.is_empty() { c".".into() } else { path };
    search_path_in(bin, &list, state.strict(), state.strict_base_fd())
}
