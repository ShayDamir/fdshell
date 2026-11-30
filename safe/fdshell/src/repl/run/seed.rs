// mutants: -C --lib -C --test -C repl -C --test -C trap -C --test -C history -- -E 'binary(repl) | binary(trap) | binary(history)'

//! The start of the read loop, kept apart from the loop itself: the state seeded
//! before the first prompt — `$0`, the interactive flag, the signal handlers and
//! the `COLUMNS`/`LINES` cache. The loop is `repl/run.rs`'s; its end is `finish`'s.

use error_stack::{Report, ResultExt};

use crate::app::AppError;
use crate::options::{HISTEXPAND, IGNOREEOF};
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ShortCStr};

/// Seed `$0` with the invocation name and the interactive flag for the REPL.
/// Only this path needs them: `-c` and script-file modes seed `$0` before
/// dispatching and never enter the read loop.
pub(crate) fn seed_state(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    let program = ImportedStr::shell(ShortCStr::from(c"fdshell"));
    // The `is_tty` syscall precedes the borrow: it is a syscall, and a held
    // `RefMut` poisons every nested borrow.
    let interactive = sys::IN.is_tty().change_context(AppError::Read)?;
    // The `sigaction` syscall, like `is_tty`, precedes the borrow. Recording
    // SIGWINCH is what keeps an interactive shell alive through a resize: the
    // default disposition terminates it (bash installs its own handler here), and
    // SIGINT is the interrupt the prompt session answers (task #645) — bash installs
    // its handler for an interactive shell only, so a non-interactive one keeps the
    // kernel's action and every existing `-c` row stays green.
    if interactive {
        crate::winsize::install_handler();
        crate::interrupt::install_handler();
    }
    let mut state = cell.borrow_mut().change_context(AppError::Borrow)?;
    state.set_program_name(program);
    state.interactive = interactive;
    // Like bash, `ignoreeof` is on only when stdin is a terminal, so a stray
    // Ctrl+D does not kill an interactive shell. The flag is cached because
    // the EOF policy is the conjunction of the option bit and interactivity:
    // a pipe's EOF is sticky, so ignoring it there livelocks (task #291).
    // `histexpand` is seeded by the same test (task #21): bash expands history in an interactive
    // shell only, so a script, a pipe and a `-c` run read `!!` as data (measured); from inside the
    // shell, `set +H` turns it back off.
    if interactive {
        state.options |= IGNOREEOF;
        state.options |= HISTEXPAND;
    }
    // `COLUMNS`/`LINES`: the session's one `TIOCGWINSZ`, cached in the state so
    // every later read is data. `winsize` owns the rule and its invalidation.
    crate::winsize::seed(&mut state, interactive);
    Ok(())
}
