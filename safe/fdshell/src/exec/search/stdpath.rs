// mutants: -C --lib -C --test -C strict -- -E 'test(/^exec::search::/) | binary(strict)'

//! The default-path search (task #704): the file a `command -p` name resolves to,
//! searched through the system's default path instead of `$PATH` — the same strict
//! machinery, with the directory list as data. bash's `CMD_STDPATH` bypasses its
//! hash table, so no table entry is consulted or filled here either.

use error_stack::Report;
use sys::{LocalFd, ShortCStr};

use crate::error::child_process::ChildProcessError;

use super::open_checked;
use super::path::search_path_in;

/// Open the file a `command -p` name names: a word carrying `/` **is** the program
/// (its own absolute or relative path, resolved like every program word), and a
/// bare name is searched entry by entry through `confstr(_CS_PATH)`, the POSIX
/// minimum standing in for a platform that reports no such string. Strict bans the
/// same absolute names and entries the `PATH` search bans.
pub(crate) fn resolve_std_path(
    bin: &ShortCStr,
    strict: bool,
    cwd: Option<&LocalFd>,
) -> Result<LocalFd, Report<ChildProcessError>> {
    if bin.contains(b'/') {
        return open_checked(bin, strict, cwd);
    }
    let fallback: ShortCStr = c"/bin:/usr/bin".into();
    let list = sys::env::cs_path().unwrap_or(fallback);
    search_path_in(bin, &list, strict, cwd)
        .and_then(|pathname| open_checked(&pathname, strict, cwd))
}
