// mutants: -C --lib -C --test -C hash -- -E 'test(/^intercept::hash_cmd::/) | binary(hash)'

//! `hash`'s listing surfaces: the bare `name<TAB>path` rows with the
//! `hash: hash table empty` message, and the `-l` re-input form
//! `builtin hash -p <path> <name>` (measured).

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use error_stack::Report;
use sys::ShortCStr;

/// The listing: bare `name<TAB>path` rows, or `-l`'s re-input lines. An
/// empty table prints nothing for `-l` and the empty message for the bare
/// form, both rc 0 (measured).
pub(super) fn list(state: &ShellState, portable: bool) -> Result<i32, Report<CmdError>> {
    if state.hash_table.is_empty() {
        return empty(portable);
    }
    for (name, path) in &state.hash_table {
        row(name, path, portable)?;
    }
    Ok(0)
}

/// The empty table's answer: `-l` stays silent, the bare form prints
/// `hash: hash table empty` on stdout, rc 0.
fn empty(portable: bool) -> Result<i32, Report<CmdError>> {
    if portable {
        return Ok(0);
    }
    let message: ShortCStr = c"hash: hash table empty\n".into();
    super::write_line(&message)?;
    Ok(0)
}

/// One listing row: `name<TAB>path`, or `-l`'s quoted re-input line.
fn row(name: &ShortCStr, path: &ShortCStr, portable: bool) -> Result<(), Report<CmdError>> {
    if portable {
        return super::write_line(&portable_line(name, path)?);
    }
    let tab: ShortCStr = c"\t".into();
    let nl: ShortCStr = c"\n".into();
    super::write_line(&ShortCStr::concat(&[name, &tab, path, &nl]))
}

/// The `-l` line: `builtin hash -p <path> <name>`, both quoted by the
/// measured rule (quote.rs).
fn portable_line(name: &ShortCStr, path: &ShortCStr) -> Result<ShortCStr, Report<CmdError>> {
    let head: ShortCStr = c"builtin hash -p ".into();
    let space: ShortCStr = c" ".into();
    let nl: ShortCStr = c"\n".into();
    Ok(ShortCStr::concat(&[
        &head,
        &super::quote::quote(path)?,
        &space,
        &super::quote::quote(name)?,
        &nl,
    ]))
}
