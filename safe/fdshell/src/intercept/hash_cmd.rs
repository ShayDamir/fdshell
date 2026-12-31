// mutants: --include-test fdshell --include-test hash --include-test xtrace

//! `hash [-l] [-r] [-d] [-t] [-p pathname] [name …]` — the command lookup
//! table (bash compat).
//!
//! External lookups consult the table before PATH (`exec::resolve_path_str`)
//! and successful PATH searches store their result, so a pinned or cached
//! path skips the scan. Every word `hash` consumes is a **substitution**
//! surface: the words go through the argument pipeline (`substitute_args` —
//! tilde, `$name`, `$( … )`, backticks, `$(( … ))`, `%fd`, escape pairs, IFS
//! splitting, pathname expansion), and the options are parsed on the
//! **expanded** fields, as bash parses them after expansion. The table is
//! keyed by the expanded name, the same shape `prehash` stores for an
//! expanded word 0, so `hash a\*` and `a\*` meet on the key `a*`.

mod drop;
mod help;
mod listing;
mod opts;
mod pin;
mod quote;
mod tell;

use crate::error::cmd::CmdError;
use crate::state::ShellState;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The expanded field list travels back to the frame, so `$_` is the last
/// **expanded** word the command consumed.
pub(crate) fn run_hash(
    line: &[u8],
    cmdline: &crate::parse::CommandLine,
    cell: &ForkCell<ShellState>,
) -> Result<Option<Vec<ShortCStr>>, Report<CmdError>> {
    super::validation::validate_intercept_traced(line, "hash", cmdline, cell)?;
    // The expansion re-borrows the `ForkCell` (IFS, `dotglob`, `%fd`), so it
    // runs **before** the state borrow — never across it (LESSONS "Never hold
    // a ForkCell borrow across a recursive call that re-borrows").
    let words = crate::substitute::substitute_args(
        &cmdline.args,
        &cmdline.args_mask,
        &cmdline.args_span,
        &cmdline.args_quoted,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    if crate::help_scan::short(&words, b"lrtd", b"p", b"") {
        crate::help_scan::print(help::HELP);
        cell.borrow_mut()
            .change_context(CmdError::Never)?
            .set_last_exit(2);
        return Ok(Some(words));
    }
    crate::xtrace::trace(b"hash", &words, cell);
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let exit = dispatch(&words, &mut state)?;
    state.set_last_exit(exit);
    Ok(Some(words))
}

/// Options are read on the expanded fields: `hash $(echo -r)` clears the
/// table, `hash -d $(echo ls)` deletes the expanded name. The branch order
/// is GNU's (measured): the needarg checks, `-r`'s flush, `-t`, `-p`, `-d`,
/// then the listing or the bare name shapes — 1 word prints, 2 words pin
/// (fdshell's extension), 3+ run bash's per-name loop.
fn dispatch(fields: &[ShortCStr], state: &mut ShellState) -> Result<i32, Report<CmdError>> {
    let opts = opts::parse(fields)?;
    let names = opts.names;
    // GNU's needarg checks (measured): `-d`/`-t` with no names and `-p` with
    // no names are usage errors, before any action runs.
    if names.is_empty() && (opts.delete || opts.translate || opts.pathname.is_some()) {
        bail!(CmdError::HashUsage);
    }
    if opts.reset {
        // `-r` alone clears the table silently; `-r name…` removes the listed
        // entries (fdshell's extension), then the action chain continues.
        let acting = opts.translate || opts.delete || opts.pathname.is_some();
        if names.is_empty() {
            state.hash_table.clear();
            return Ok(0);
        }
        for name in names {
            state.hash_table.remove(name);
        }
        if !acting {
            return Ok(0);
        }
    }
    if opts.translate {
        return tell::translate(names, opts.list, state);
    }
    if let Some(path) = opts.pathname {
        return Ok(pin::insert_all(names, path, state));
    }
    if opts.delete {
        return drop::delete_names(names, state);
    }
    match names {
        [] => listing::list(state, opts.list),
        [name] => pin::lookup(name, state),
        [name, path] => Ok(pin::insert(name, path, state)),
        _ => pin::rehash_each(names, state),
    }
}

/// Write one line to the user's stdout; a failing write is a fact about their
/// environment they can act on (§4.7), so it propagates (LESSONS: "A NUL byte
/// is reachable only at the entry points that ingest outside bytes").
pub(super) fn write_line(line: &ShortCStr) -> Result<(), Report<CmdError>> {
    let bytes = line.as_bytes().change_context(CmdError::Never)?;
    sys::OUT
        .write_all(bytes)
        .change_context(CmdError::HashWriteFailed)?;
    Ok(())
}

#[cfg(test)]
mod tests;
