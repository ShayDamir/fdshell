// mutants: -C --lib -C --test -C unset -C --test -C last_arg -- -E 'test(/^run_dispatch::unset::/) | binary(unset) | binary(last_arg)'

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

use crate::error::cmd::CmdError;
use crate::optparse::{self, Outcome};
use crate::parse::UnsetTarget;
use crate::parse::detect_keyword::unset::SPEC;
use crate::state::ShellState;
use crate::state::functions::UnsetNamespace;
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
    let status = apply(options, targets, &mut state);
    let last = crate::last_arg::last_word_by(targets, &stored_name, &ShortCStr::from(c"unset"));
    state.set_last_arg(last);
    state.set_last_exit(status);
    Ok(())
}

/// The letters' meaning, and the status the statement leaves: a rejected letter
/// and the `-f`+`-v` conflict each report and remove nothing, and an accepted
/// scan reaches the namespace its letters select.
fn apply(options: &Outcome, targets: &[UnsetTarget], state: &mut ShellState) -> i32 {
    match options {
        Outcome::Rejected { letter } => {
            sys::ERR
                .write_all(&optparse::rejected_message(&SPEC, *letter))
                .ok();
            2
        }
        Outcome::Accepted { letters, .. } => {
            if letters.contains(&b'f') && letters.contains(&b'v') {
                sys::ERR.write_all(CONFLICT).ok();
                return 1;
            }
            let namespace = namespace(letters);
            for target in targets {
                unset_one(state, target, namespace);
            }
            0
        }
    }
}

/// bash's measured precedence `-f` > `-n` > `-v`: `-f` names the function store,
/// `-n` a nameref store fdshell does not have — so it removes nothing, `None`
/// here — `-v` the variable stores, and no letter at all is #386's
/// variable-first-then-function rule.
fn namespace(letters: &[u8]) -> Option<UnsetNamespace> {
    if letters.contains(&b'f') {
        return Some(UnsetNamespace::Function);
    }
    if letters.contains(&b'n') {
        return None;
    }
    if letters.contains(&b'v') {
        return Some(UnsetNamespace::Variable);
    }
    Some(UnsetNamespace::Auto)
}

/// One operand, inside the namespace the letters select. `%name` closes the
/// descriptor, drops an fd array of that name, and detaches a named task only —
/// a plain-`&` job is unnamed and stays `wait`'s to reap (task #326). Those `%`
/// arms are unchanged by tasks #386 and #510: the letters never reach them. A
/// plain name is never an fd — the `%` = fd namespace rule (STYLE §5).
fn unset_one(state: &mut ShellState, target: &UnsetTarget, namespace: Option<UnsetNamespace>) {
    match target {
        UnsetTarget::Fd(name) => {
            state.fds.remove(name);
            state.arrays.remove(name);
            state.jobs.remove_named(name);
        }
        UnsetTarget::FdArrayEntry { var, source } => state.remove_array_entry(var, source),
        // An array entry is a **variable** (task #532): `-v` and no letter reach
        // it, `-f` (the function store) and `-n` (a nameref store fdshell does not
        // have) do not — bash measures `[1 2]` left alone under both.
        UnsetTarget::ArrayEntry { name, subscript } => {
            if matches!(
                namespace,
                Some(UnsetNamespace::Variable) | Some(UnsetNamespace::Auto)
            ) {
                state.remove_str_element(name, *subscript);
            }
        }
        UnsetTarget::Var(name) => {
            if let Some(namespace) = namespace {
                state.unset_in(name, namespace);
            }
        }
    }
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
