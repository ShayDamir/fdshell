// mutants: -C --lib -C --test -C repl -- -E 'test(/^repl::/) | binary(repl)'

//! The editing mode the decorator's `--keymap` flag reports (task #673): the
//! line layer's mode state, written at the prompt boundary, so the init script
//! can hand it to `starship prompt` as `--keymap=$KEYMAP`.
//!
//! The **vocabulary** is bash's and zsh's `$KEYMAP` spelling — `viins` for the
//! insert mode, `vicmd` for the normal one — because that is the pair starship's
//! `character` module matches. Measured on this host 2026-12-16 (starship 1.28.0):
//! `STARSHIP_SHELL=fdshell` with `--keymap=viins` and with `--keymap=vicmd` both draw
//! the insert symbol, because upstream collapses the shell name to `Shell::Unknown`
//! and every unknown value answers Insert; `STARSHIP_SHELL=zsh` with `--keymap=vicmd`
//! draws the normal symbol. The value is therefore **invisible in today's render**:
//! the supplier is honest, and it becomes render-visible only when upstream adds
//! `Shell::Fdshell` (STARSHIP_UPSTREAM.md §2.1). The proof of delivery is the argument
//! reaching the decorator, not a difference on the wire.
//!
//! The **default is `Insert`**, reported as `viins`: it is the editor's
//! documented default (`crate::repl::line::editor::map` — readline's documented
//! default for a key nothing is bound to) and starship's own clap default, so
//! passing it explicitly changes no render. The flag keeps its honest default.
//!
//! **No key changes the mode today.** The decoder names `Key::Escape` and the
//! map binds it to `Action::Unbound` ("the owner binds it"), so every prompt
//! answers the default. The mode keys, the transitions and the mode's
//! cross-prompt home are task #775; when they land the mode must persist across
//! prompts (bash's `set -o vi` rule), so its home moves to `ShellState` and the
//! editor transitions it — the write site here and the reported vocabulary do
//! not change.
//!
//! The **write is the store row only** — no export row (the `$CMD_DURATION` and
//! `PIPESTATUS` precedent): the consumer is the prompt layer's expansion, and
//! the init script passes the value on as an argument, exactly as it does for
//! `--cmd-duration`. A user assignment wins until the next prompt boundary and
//! is then repopulated, and `unset KEYMAP` is repopulated the same way (the
//! winsize/`CMD_DURATION` refill rule). Non-interactive runs (`-c`, script
//! files) never enter `read_input`, so they never write it. Unlike
//! `$CMD_DURATION` there is no first-prompt gap: the write precedes the first
//! expansion, so a `set -u` reference is never unset at expansion time.

use error_stack::{Report, ResultExt};

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::app::AppError;
use crate::state::ShellState;

/// The editing mode, in the `$KEYMAP` vocabulary: the insert mode every shell
/// starts in, and the normal mode a mode key would select (#775).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Keymap {
    /// The mode the editor starts in, and the one nothing changes it out of yet.
    #[default]
    Insert,
    /// The normal mode: reachable only once a key selects it (#775).
    Normal,
}

impl Keymap {
    /// The value the flag carries: the `$KEYMAP` spelling of this mode, and
    /// nothing else — no length, no delimiter, no shell name.
    pub(crate) fn reported(self) -> ShortCStr {
        match self {
            Self::Insert => ShortCStr::from(c"viins"),
            Self::Normal => ShortCStr::from(c"vicmd"),
        }
    }
}

/// The prompt boundary's one write, [`crate::repl::run`]'s `read_input` before
/// it draws the primary prompt: the value is complete before `PS1` expands and
/// before `PROMPT_COMMAND` runs, which is what makes it readable *by* the hook
/// (the `$CMD_DURATION` rule). The borrow ends inside this call — there is no
/// syscall here, so nothing is held across one.
pub(crate) fn write(cell: &ForkCell<ShellState>) -> Result<(), Report<AppError>> {
    let mut state = cell.borrow_mut().change_context(AppError::Borrow)?;
    let value = ImportedStr::shell(Keymap::default().reported());
    state.set_var(c"KEYMAP".into(), value);
    Ok(())
}

#[cfg(test)]
mod tests;
