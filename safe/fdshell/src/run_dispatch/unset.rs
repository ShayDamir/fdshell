// mutants: --include-test fdshell --include-test declare --include-test unset --include-test last_arg

//! `unset`'s run half (tasks #290, #510): the option letters choose the
//! namespace, every operand is applied in the order it was written, and the two
//! usage reports live **here** — where bash puts them — so the script runs on.
//!
//! The detector stays infallible (LESSONS, task #290: a parse-level rejection is
//! a whole statement), so a rejected letter and the `-f`+`-v` conflict are
//! reported at run time: bash's line, bash's status, nothing removed. The fd
//! arms live here too, next to the other descriptor bookkeeping, and are
//! **orthogonal to the letters** — `%name` / `%arr[%src]` keep their arms
//! whatever the options are (STYLE §5; #386 left them unchanged). A plain name's
//! whole footprint is one [`ShellState::unset_in`] call, because the state owns
//! the stores the name can reach.

mod letters;

use crate::error::cmd::CmdError;
use crate::optparse::Outcome;
use crate::parse::UnsetTarget;
use crate::state::functions::UnsetNamespace;
use crate::state::{ShellState, readonly};
use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// bash's conflict line, which is not the shared grammar's (it renders only the
/// invalid-option pair), so the literal lives here.
const CONFLICT: &[u8] = b"unset: cannot simultaneously unset a function and a variable\n";

/// Apply the operand list, then record `$_` and the exit status: bash's `$_`
/// is the last operand's name (the word as written for a shell variable, `%`
/// stripped for an fd one, the array name for `%arr[%src]`), and with no
/// operands it falls back to the command word itself (measured, task #290).
pub(super) fn run(
    options: &Outcome,
    targets: &[UnsetTarget],
    cell: &ForkCell<ShellState>,
) -> Result<(), Report<CmdError>> {
    let mut state = cell.borrow_mut().change_context(CmdError::Never)?;
    let status = letters::apply(options, targets, &mut state)?;
    let last = crate::last_arg::last_word_by(targets, &stored_name, &ShortCStr::from(c"unset"));
    state.set_last_arg(last);
    state.set_last_exit(status);
    Ok(())
}

/// One operand, inside the namespace the letters select. `%name` closes the
/// descriptor, drops an fd array of that name, and detaches a named task only —
/// a plain-`&` job is unnamed and stays `wait`'s to reap (task #326). Those `%`
/// arms are unchanged by tasks #386 and #510: the letters never reach them. A
/// plain name is never an fd — the `%` = fd namespace rule (STYLE §5).
fn unset_one(
    state: &mut ShellState,
    target: &UnsetTarget,
    namespace: Option<UnsetNamespace>,
) -> Result<bool, Report<CmdError>> {
    match target {
        UnsetTarget::Fd(name) => {
            // Record the first touch before removing (task #46): inside a
            // scope the outer binding comes back at the block's end, while
            // the named-job detachment stays global as before.
            state.record_fd_touch(name)?;
            state.fds.remove(name);
            state.arrays.remove(name);
            state.jobs.remove_named(name);
            Ok(false)
        }
        UnsetTarget::FdArrayEntry { var, source } => {
            state.remove_array_entry(var, source)?;
            Ok(false)
        }
        // An array entry is a **variable** (task #532): `-v` and no letter reach
        // it, `-f` (the function store) and `-n` (a nameref store fdshell does not
        // have) do not — bash measures `[1 2]` left alone under both.
        UnsetTarget::ArrayEntry { name, subscript } => {
            if matches!(
                namespace,
                Some(UnsetNamespace::Variable) | Some(UnsetNamespace::Auto)
            ) {
                if refuse(state, name) {
                    return Ok(true);
                }
                state.remove_str_element(name, *subscript);
            }
            Ok(false)
        }
        UnsetTarget::Var(name) => {
            if let Some(namespace) = namespace {
                if refuse(state, name) {
                    return Ok(true);
                }
                state.unset_in(name, namespace);
            }
            Ok(false)
        }
    }
}

/// A readonly name is refused with `unset`'s own line and **kept** (task #732);
/// the answer is whether it was refused, which is the statement's status.
fn refuse(state: &mut ShellState, name: &ShortCStr) -> bool {
    readonly::refuses(state, name)
}

/// The name `unset` leaves in `$_` for one operand: an array entry reports the
/// **array** name (#290's rule for `%arr[%src]`).
fn stored_name(target: &UnsetTarget) -> ShortCStr {
    match target {
        UnsetTarget::Fd(name) | UnsetTarget::Var(name) => name.clone(),
        UnsetTarget::FdArrayEntry { var, .. } => var.clone(),
        UnsetTarget::ArrayEntry { name, .. } => name.clone(),
    }
}
