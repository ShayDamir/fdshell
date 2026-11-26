// mutants: -C --lib -C --test -C cmd_duration -- -E 'test(/^cmd_duration::/) | binary(cmd_duration)'

//! `$CMD_DURATION`: the span of the input the REPL ran last, in whole milliseconds —
//! the number the decorator protocol consumes (`--cmd-duration=<ms>`). The name is
//! fdshell's own (it spells the protocol flag, and fish's `$CMD_DURATION` already has
//! this exact semantic); no bash-compat claim is made for it, and the mechanism is
//! starship-independent. bash reaches the same number with a `DEBUG` trap — or `PS0`
//! plus `starship time` on ≥ 4.4 — because neither half computes a span inside the
//! shell: two forks per prompt. fdshell records the span itself, in-process, so a
//! prompt pays two clock reads for it.
//!
//! The rules, in one list:
//!
//! * [`timed`] wraps **one whole input** the REPL runs: a start stamp, the run, an end
//!   stamp, one write. Both stamps come from `sys::clock::monotonic_us` — it never runs
//!   backwards, so the delta cannot underflow. The epoch clock bash's protocol prints
//!   (`realtime_us`, `starship time`'s answer) is not the surface here: fdshell answers
//!   the duration, not a start stamp, so no wall-clock jump distorts it and a consumer
//!   needs no fork per prompt.
//! * One span per input, whatever the run returned — a parse error, a loop-control
//!   signal, a report, a signal death all answer the span the shell **waited**, exactly
//!   like a clean exit: the decision takes stamps and nothing else. A multi-command line
//!   is **one** span (bash re-stamps per command, so its number is the last command
//!   only — divergence).
//! * Both stamps, or nothing ([`written`]): a failed clock read writes nothing, and a
//!   run's own error is never swallowed by it. A blank line runs nothing, so nothing is
//!   written and the name keeps the last real command's value (bash's number grows by
//!   the idle time instead — divergence).
//! * The value is complete **before** `PROMPT_COMMAND` runs — that is what makes it
//!   readable *by* the hook. bash's number at hook time is time since the hook's own
//!   first command, because its `DEBUG` trap fires per command including the hook's —
//!   divergence, and the reason the value must be read before the hook moves it.
//! * The write is the store row only — no export row (the `PIPESTATUS` precedent):
//!   `export -p` lists nothing and a child's environment has no row; the consumer is
//!   the prompt layer's expansion, and an init script passes the value on as an
//!   argument. The value is a plain decimal count of whole milliseconds — no sign, no
//!   leading zeros, no unit — and a sub-millisecond run answers `0`. A user assignment
//!   lands in the store like any other (winsize's rule), `unset` takes it away, and the
//!   next run repopulates it.
//! * `handle` is the wrapper's only caller, so non-interactive runs (`-c`, script files)
//!   never write it. The first prompt of a session has nothing to show: the name is
//!   unset, so it expands empty (under `nounset` a reference is the existing prompt
//!   rule's report and the prompt draws its unexpanded text).
//!
//! The observable half is the pty rows of `safe/fdshell/tests/cmd_duration.rs`; the
//! decision and the render are pinned in-process by `cmd_duration/tests.rs`.

use error_stack::Report;

use sys::ImportedStr;
use sys::fork_cell::ForkCell;

use crate::error::cmd::CmdError;
use crate::state::ShellState;

/// Run one REPL input inside the recording window: stamp, run `f`, stamp, write —
/// and return what `f` returned, so the window never swallows the run's own report
/// (and a clock failure never replaces it: [`written`] answers `None` and nothing is
/// written). The shape is [`crate::cond::errexit::gated`]'s — no borrow is held across
/// `f`, the clock reads need no borrow, and the write borrows only after `f` is done.
pub(crate) fn timed<F>(cell: &ForkCell<ShellState>, f: F) -> Result<(), Report<CmdError>>
where
    F: FnOnce() -> Result<(), Report<CmdError>>,
{
    let start = sys::clock::monotonic_us().ok();
    let result = f();
    let end = sys::clock::monotonic_us().ok();
    if let Some(ms) = written(start, end)
        && let Ok(mut state) = cell.borrow_mut()
    {
        write_ms(&mut state, ms);
    }
    result
}

/// Both stamps, or nothing: the decision as pure data, so every arm is pinnable
/// in-process. The subtraction is the direction — `end - start`, safe because both
/// stamps are the monotonic clock (LESSONS: "saturating_sub hides an inverted time
/// delta as a silent zero" pins the direction as data and windows the clock half) —
/// and the division is the truncation to whole milliseconds (a sub-ms span answers
/// `0`).
fn written(start: Option<u64>, end: Option<u64>) -> Option<u64> {
    let (Some(start), Some(end)) = (start, end) else {
        return None;
    };
    Some((end - start) / 1000)
}

/// One name, written through the store's one setter entry — the store row and nothing
/// else, so `export -p` lists nothing for it and the existing child-env path ships no
/// row. A decimal number formats NUL-free, so the failure `sys::format!` reports is not
/// reachable here.
fn write_ms(state: &mut ShellState, ms: u64) {
    let Ok(value) = sys::format!("{ms}") else {
        return;
    };
    let value = ImportedStr::shell(value);
    state.set_var(c"CMD_DURATION".into(), value);
}

#[cfg(test)]
mod tests;
