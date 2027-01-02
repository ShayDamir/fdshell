// mutants: --include-test fdshell --include-test config

//! Startup configuration: when an interactive fdshell is launched it reads
//! one script in fdshell syntax and runs it in the current shell before the
//! first prompt — the prompt, default options, aliases, functions and
//! `PROMPT_COMMAND` a user wants set from the start. The path is resolved
//! once, under a brief borrow and through the one variable lookup, before
//! the history load, so a configuration that names `HISTFILE` is honoured
//! by the startup read; the borrow never survives into the run.

pub(crate) mod load;
pub(crate) mod path;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::state::ShellState;

/// Load the startup configuration when this shell is interactive; a
/// non-interactive run, or one with no resolvable path, loads nothing.
pub(crate) fn load_at_startup(cell: &ForkCell<ShellState>) {
    let Some(path) = resolve_path(cell) else {
        return;
    };
    load::load(&path, cell);
}

/// The configuration path for this shell, or `None` when it is not
/// interactive or no `XDG_CONFIG_HOME`/`HOME` yields one. Both names are
/// read once, here, through the store-then-environment lookup.
fn resolve_path(cell: &ForkCell<ShellState>) -> Option<ShortCStr> {
    let state = cell.borrow().ok()?;
    if !state.interactive {
        return None;
    }
    let xdg = state.var_value(&ShortCStr::from(c"XDG_CONFIG_HOME"));
    let home = state.var_value(&ShortCStr::from(c"HOME"));
    path::resolve(xdg.as_ref(), home.as_ref())
}

#[cfg(test)]
mod tests;
