// mutants: -C --lib -C --test -C envvars -- -E 'test(/^envvars::/) | binary(envvars)'

//! `PWD`, `OLDPWD` and `SHLVL`: the names the shell maintains for a decorator's
//! init script, written the way [`crate::winsize`] writes its pair — the variables
//! live in the stores that already own visible names (`strings` and `exports`),
//! so a user assignment reaches them and the export to children needs no new
//! path: `exec/environ.rs` already ships every name the filter allows. One
//! fact, one owner.
//!
//! **`PWD` is the printed path** — [`sys::env::getcwd`], never the cwd's stored
//! `Origin` (LESSONS: "The cwd's printable path is `getcwd`, not its `Origin`").
//! That is the shell's documented single source for the cwd's path, and the
//! split stays intact: the printed path is `getcwd`, the prompt's `\w` is
//! provenance (task #619, untouched), the *variable* is `getcwd` at write time.
//! `cd` never follows a symlink (`O_NOFOLLOW`), so `getcwd` equals bash's logical
//! `PWD` on every path fdshell reaches. bash re-exports `PWD` after
//! `unset PWD` + `cd` (measured 2026-11-27), so [`refresh_pwd`] writes **both**
//! rows; a failing `getcwd` writes nothing.
//!
//! **`OLDPWD` is the previous cwd's printed path**, captured by [`crate::cd`]
//! **before** the move and written to both rows on every *successful* `cd` — XCU
//! `cd` requires the set once `PWD` is set. It is **not seeded at startup**: bash
//! measures the name unset at a clean startup and blanks an inherited row there
//! (2026-12-16), so only a move gives it a value, and a failing `cd` leaves it
//! alone. `cd -` keeps resolving against the `%OLDCWD` fd variable; the name is a
//! visible, exported variable and nothing more (README).
//!
//! **`SHLVL` is a startup rule, not a per-fork rule**: at startup the shell
//! parses the inherited row and takes `parsed + 1`, and nothing else ever moves
//! it — a `$( … )` child answers the parent's number (measured), because the
//! child shell is what increments. The parse is **strict base-10 decimal, whole
//! value, parse failure → 0** (bash's `010` is 11 and its `abc`, `0x10`, `+3`,
//! whitespace-padded and negative rows are all 1 — measured); bash's `INT_MAX`
//! and negative rows are pinned divergences, matching the `PROMPT_DIRTRIM`
//! precedent, so no base-0 parser is built to chase them.
//!
//! README owns the user wording; every number here is a bash 5.3.9 measurement
//! on this box (2026-11-27), `OLDPWD` re-measured on bash 5.3.20 (2026-12-16), and
//! the pinnable rows are the two pure halves.

use sys::ImportedStr;
use sys::ShortCStr;
use sys::SyscallError;

use crate::state::ShellState;

/// The startup seed, at the one site that already pins `%CWD`
/// (`state/setters.rs::insert_cwd`, which `main.rs` calls for every entry path
/// before the mode split). Both names go to both stores.
pub(crate) fn seed(state: &mut ShellState) {
    refresh_pwd(state);
    let name: ShortCStr = c"SHLVL".into();
    let value = level(inherited(state, &name));
    store(state, name, value);
}

/// The post-`cd` write of `PWD`, through the same two rows the seed writes.
pub(crate) fn refresh_pwd(state: &mut ShellState) {
    let Some(path) = printed() else {
        return;
    };
    store(state, c"PWD".into(), path);
}

/// The post-`cd` write of `OLDPWD`: the previous cwd's printed path, captured by
/// the caller **before** the move, into the same two rows — the `refresh_pwd`
/// shape over a value the caller already holds. `None` is the failing `getcwd`,
/// the "no news" answer, so nothing is written and the name keeps its old value.
pub(crate) fn refresh_oldpwd(state: &mut ShellState, old: Option<ShortCStr>) {
    let Some(path) = old else {
        return;
    };
    store(state, c"OLDPWD".into(), path);
}

/// The rule table's **data** half for `SHLVL`: the inherited row in, the shell's
/// own number out, so every measured row is pinnable in-process. A digit run
/// that no strict decimal parse can read answers `0 + 1`.
fn level(inherited: Option<&ShortCStr>) -> ShortCStr {
    let next = inherited.and_then(parse_decimal).unwrap_or_default();
    sys::format!("{}", next.saturating_add(1)).unwrap_or_else(|_| ShortCStr::new())
}

/// The **data** half of the `PWD` write: the syscall's answer in, the value out.
/// A failing `getcwd` is the "no news" answer — nothing is written. A borrowed
/// path converts from its slice; only an over-4-KiB path owns its bytes.
fn printable(cwd: Result<sys::env::Cwd<'_>, SyscallError>) -> Option<ShortCStr> {
    match cwd {
        Ok(sys::env::Cwd::Borrowed(bytes)) => ShortCStr::from_slice(bytes).ok(),
        Ok(sys::env::Cwd::Owned(bytes)) => ShortCStr::from_vec(bytes).ok(),
        Err(_) => None,
    }
}

/// The cwd's printed path **now** — the value `PWD` writes, and the old-cwd
/// capture [`crate::cd`] reads before a move.
pub(crate) fn printed() -> Option<ShortCStr> {
    let mut buf = [0u8; 4096];
    printable(sys::env::getcwd_into_or_owned(&mut buf))
}

/// Strict base-10 decimal over the **whole** value: `parse_base0_uint` is not
/// the right helper here, because bash's `010` is 10 (measured 11) and its `0x10`
/// is not a number at all. An unreadable value is `None`, which the rule answers as
/// `0 + 1`; the empty value is **readable** — the loop does not run, so it returns
/// `Some(0)` and its answer arrives through that path.
fn parse_decimal(value: &ShortCStr) -> Option<u64> {
    let bytes = value.as_bytes().ok()?;
    let mut n: u64 = 0;
    for &byte in bytes {
        let digit = u64::from(byte).checked_sub(u64::from(b'0'))?;
        if digit > 9 {
            return None;
        }
        n = n.saturating_mul(10).saturating_add(digit);
    }
    Some(n)
}

/// The inherited row, read on the startup `environ` snapshot — the same table
/// `$HOME` and `~` fall back to (LESSONS #282: one fact, one lookup).
fn inherited<'a>(state: &'a ShellState, name: &ShortCStr) -> Option<&'a ShortCStr> {
    state
        .environ
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// One name, written the way the `export` builtin writes one — the store row
/// through `set_var` and the export row next to it — so `envfilter` still decides
/// it per name. A decimal number and a `getcwd` path are NUL-free, so the failure
/// `sys::format!` and `from_vec` report is not reachable here.
fn store(state: &mut ShellState, name: ShortCStr, value: ShortCStr) {
    let value = ImportedStr::shell(value);
    state.set_var(name.clone(), value.clone());
    state.exports.insert(name, Some(value));
}

#[cfg(test)]
mod tests;
