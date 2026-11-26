// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! Resolving the prompt bytes to draw before one read: the `PS1`/`PS2` shell
//! variable when stdin is a terminal, the bash default when the variable is
//! unset, and nothing off-terminal (bash draws no prompt there either). The
//! bytes are then decoded and rendered — the record and the contract of that
//! pass are in the module doc of `decode.rs`. Between the two sits the
//! expansion stage (task #620): literal runs are expanded by parameter
//! expansion, command substitution and arithmetic expansion, gated by the
//! `promptvars` shopt and read here so no borrow of the state is held across it
//! (LESSONS: "Never hold a ForkCell borrow across a recursive call that
//! re-borrows"); the grammar of that stage is in `render/expand.rs`. `PS4` (task
//! #621) shares the pipeline through `resolve_ps4`: the shopt gates it as it
//! gates these two, while the tty gate and the marker bytes are the drawers' own.
//!
//! `PS0` (task #622) is the **third** drawer, and the only one of the four that is
//! not a prompt: bash *displays* its value — it does not execute it — after reading
//! a line and before the command runs. It shares the tty gate and the shopt with
//! `PS1`/`PS2` and the marker policy with them; its own rules (no default string, a
//! stderr drawer, no trailing newline, the display placed before the command
//! counter moves) are in `ps0.rs`.
//!
//! `PROMPT_COMMAND` (task #653) is epic #199's hook, and it sits **ahead of** this
//! pipeline, not inside it: bash runs the value as a command list before it expands
//! `PS1`, so the run happens before any of the decode/render/width work below. Only the
//! primary drawer takes that step — `primary` is its entry, and `PS2` keeps calling the
//! plain pipeline — and the gate, the order and the failure policy are `command.rs`'s.

mod command;
mod decode;
pub(super) mod ps0;
mod render;
mod segment;
pub(crate) mod sized;
mod value;
pub(crate) mod width;

use decode::Markers;
use render::PromptVars;
use sized::{flatten, resolve_record};

use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::options::PROMPTVARS;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

/// The primary prompt: the hook first, then the pipeline's answer for `PS1` — the
/// drawer that runs `PROMPT_COMMAND` is this one alone (bash runs the value as a command
/// list before it expands and draws `PS1`), and the read loop's `PS1` call site is its
/// only caller. The gate, the order and the failure policy are `command.rs`'s; the
/// pipeline below is untouched, so `PS2` draws without the hook.
pub(crate) fn primary(
    cell: &ForkCell<ShellState>,
    default: &[u8],
) -> Result<sized::Prompt, Report<AppError>> {
    command::run(cell)?;
    sized::resolve(cell, &ShortCStr::from(c"PS1"), default)
}

/// The bytes to draw before one read: `PS1`/`PS2`'s value when stdin is a
/// terminal, and nothing off-terminal (bash draws no prompt there either). Both
/// go through the `promptvars` shopt, on by default. bash re-reads the variable
/// for every prompt, so an assignment run as a command changes the *next* prompt.
/// The gate, the shopt and the pipeline itself are in `sized.rs`, which also
/// answers the **display width** the prompt session lays its line out against
/// (task #643); this view is the byte-only one the drawers that print bytes use.
pub(crate) fn resolve(
    cell: &ForkCell<ShellState>,
    name: &ShortCStr,
    default: &[u8],
) -> Result<Vec<u8>, Report<AppError>> {
    Ok(sized::resolve(cell, name, default)?.bytes)
}

/// `PS4`'s bytes for one trace line (task #621), the same pipeline under the two
/// rules bash itself applies to `PS4` and not to `PS1`/`PS2`: it is expanded at
/// **every use** — one fork per `$( … )`, as in bash — and the tty gate does not
/// apply, because `PS4` works off-terminal (measured in `bash -c`) where
/// `PS1`/`PS2` draw nothing. The `promptvars` shopt **does** gate it, as it gates
/// the two prompt drawers (measured: `shopt -u promptvars` leaves `PS4`
/// unexpanded too), and a non-toggling `\[…\]` marker escape contributes nothing,
/// because stderr is a raw drawer (`Markers::Dropped`) while the prompt draws
/// readline's byte.
pub(crate) fn resolve_ps4(
    cell: &ForkCell<ShellState>,
    default: &[u8],
) -> Result<Vec<u8>, Report<AppError>> {
    let policy = {
        let state = cell.borrow().change_context(AppError::Borrow)?;
        if state.option_on(PROMPTVARS) {
            PromptVars::On
        } else {
            PromptVars::Off
        }
    };
    let record = resolve_record(
        cell,
        &ShortCStr::from(c"PS4"),
        default,
        policy,
        Markers::Dropped,
    )?;
    Ok(flatten(&record))
}

#[cfg(test)]
mod tests;
