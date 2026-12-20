// mutants: -C --lib -C --test -C winsize -- -E 'test(/^winsize::/) | binary(winsize)'

//! `COLUMNS` and `LINES`: the size the shell reports, and the rule that refreshes it.
//!
//! **The cache is [`ShellState::winsize`]** — bash's `lastrows`/`lastcols` pair, the
//! change-detector, nothing more. The *variables* live in the stores that already own
//! visible names (`strings` and `exports`), so a user assignment reaches them exactly
//! as bash's does, and the export to children needs no new path:
//! `exec/environ.rs` already ships every name the filter allows. One fact, one owner.
//!
//! What invalidates the cache, in one list:
//!
//! * [`seed`] — the session's one `TIOCGWINSZ`, at the `is_tty` site in `repl/run.rs`;
//! * [`check`] — the command-boundary refresh, on the same safe point as the trap table
//!   (`trap_exec::run_pending`), and only while `checkwinsize` is on;
//! * nothing else. The width math and the redraw **read** the cache and the stores; no
//!   draw re-runs the syscall (LESSONS: "Test tty-gated behavior from safe-crate
//!   integration tests via `script`").
//!
//! Every rule the code implements is a bash 5.3.9 measurement on this box
//! (2026-11-24; README owns the user wording): a real answer is copied verbatim, a
//! `0 x 0` answer never overwrites a real one — it takes the measured `80 x 24` layout
//! default at the seed only — the refresh lands **between** commands, before the next
//! one runs, and `shopt -u checkwinsize` stops it with no retroactive effect. bash does
//! **not** export the pair; fdshell does, deliberately, and `POSIX_COMPATIBILITY.md`
//! carries the divergence.

use core::fmt::Write;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;
use sys::signal::Action;

use crate::options::CHECKWINSIZE;
use crate::state::ShellState;

/// The size an interactive shell reports for a `0 x 0` terminal, measured on this box:
/// `80` columns (the layout default the editor already pins, LESSONS: "A pty's termios
/// baseline is host state, so pins are deltas against a snapshot") and `24` rows.
const MEASURED_DEFAULT: sys::Winsize = sys::Winsize {
    rows: 24,
    cols: 80,
    xpixel: 0,
    ypixel: 0,
};

/// The startup seed, at the site that already runs a syscall (`repl/run/seed.rs`'s
/// `seed_state`). A failing ioctl — stdin is not a terminal, the case bash is measured
/// on — leaves the cache `Default` and both names unset; a `0 x 0` answer on an
/// interactive session takes [`MEASURED_DEFAULT`].
pub(crate) fn seed(state: &mut ShellState, interactive: bool) {
    let Some(answer) = read_answer() else {
        return;
    };
    apply(state, answer, interactive);
}

/// The command-boundary rule: bash checks the window size after every command, at the
/// same safe point where the trap table runs. Returns whether the **layout width**
/// changed — the signal that makes the editor repaint through its redraw path — and a
/// real SIGWINCH warrants that redraw on its own, which is what [`was_flagged`] reports.
///
/// With `checkwinsize` off nothing happens at all, and a later `shopt -s` does not
/// apply the change that passed while the option was off (measured). A failed borrow or
/// a failed ioctl is no news, so the decision rests on the flag alone.
pub(crate) fn check(cell: &ForkCell<ShellState>, flagged: bool) -> bool {
    if !enabled(cell) {
        return false;
    }
    let mut repainted = false;
    if let Some(answer) = read_answer()
        && let Ok(mut state) = cell.borrow_mut()
    {
        repainted = apply(&mut state, answer, true);
    }
    repainted || flagged
}

/// The SIGWINCH bit of a consumed pending-signal mask (`sys::signal::take_pending`).
pub(crate) fn was_flagged(mask: u64) -> bool {
    mask & (1u64 << (sys::signalfd::SIGWINCH - 1)) != 0
}

/// Ask for SIGWINCH to be **recorded**, so the handler only flags and the boundary acts
/// at a safe point (LESSONS: "A real signal handler relies on glibc's `sigaction` to
/// fill the restorer (task #582)"). Survival is not what it buys — this box answers `Ign`
/// for the default disposition (measured 2026-11-24) — the flag at the boundary is the job.
pub(crate) fn install_handler() {
    if let Err(report) = sys::signal::set_action(sys::signalfd::SIGWINCH, Action::Record) {
        let _ = writeln!(crate::io::Stderr, "{report:?}");
    }
}

/// The gate: the option decides, and `shopt` reaches it through `options`' one table.
fn enabled(cell: &ForkCell<ShellState>) -> bool {
    cell.borrow()
        .is_ok_and(|state| state.option_on(CHECKWINSIZE))
}

/// The one syscall, run only by the two sites allowed to run it (the task's rule, and
/// the seam `unsafe/sys` documents for this wrapper: the fd type stays in `sys`, and
/// [`sys::IN`] is the descriptor). Not a terminal — a pipe, `/dev/null`, a plain file —
/// answers `ENOTTY`, and that is the "no news" answer: nothing is written.
fn read_answer() -> Option<sys::Winsize> {
    sys::tiocgwinsz::get(sys::IN.as_raw()).ok()
}

/// The rule table's **data** half: the answer in, the decision out, so every row of the
/// table is pinnable in-process. It writes the pair only when the answer differs from
/// the cache — so a user's `COLUMNS=40` assignment survives a boundary that saw no
/// change — and returns whether the layout **width** changed.
fn apply(state: &mut ShellState, answer: sys::Winsize, interactive: bool) -> bool {
    let Some(size) = chosen(answer, state.winsize, interactive) else {
        return false;
    };
    if size == state.winsize {
        return false;
    }
    let repainted = size.cols != state.winsize.cols;
    state.winsize = size;
    write_pair(state, size);
    repainted
}

/// Which size the shell reports: a non-zero answer verbatim (measured: a `0 x 0` answer
/// after a real one keeps the last real numbers), and [`MEASURED_DEFAULT`] only for an
/// interactive seed with nothing cached yet. A non-interactive shell reports nothing —
/// bash 5.3.9 leaves both names unset, so there is no default to write. The cache is
/// only ever all-zero, all-non-zero or the default, so "it holds a real size" is one
/// comparison, not a per-dimension one.
fn chosen(answer: sys::Winsize, cached: sys::Winsize, interactive: bool) -> Option<sys::Winsize> {
    if answer.rows != 0 && answer.cols != 0 {
        return Some(answer);
    }
    if !interactive {
        return None;
    }
    if cached != sys::Winsize::default() {
        return Some(cached);
    }
    Some(MEASURED_DEFAULT)
}

/// The pair: `COLUMNS` is the width, `LINES` the height.
fn write_pair(state: &mut ShellState, size: sys::Winsize) {
    store(state, c"COLUMNS".into(), size.cols);
    store(state, c"LINES".into(), size.rows);
}

/// One name, written the way the `export` builtin writes one — the store row through
/// `set_var` and the export row next to it — so the existing child-env path ships it and
/// `envfilter` still decides per name. A decimal number formats NUL-free, so the failure
/// `sys::format!` reports is not reachable here.
fn store(state: &mut ShellState, name: ShortCStr, value: u16) {
    let Ok(value) = sys::format!("{value}") else {
        return;
    };
    let value = ImportedStr::shell(value);
    state.set_var(name.clone(), value.clone());
    state.exports.insert(name, Some(value));
}

#[cfg(test)]
mod tests;
