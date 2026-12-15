// mutants: -C --lib -C --test -C history -- -E 'test(/^intercept::fc_cmd::/) | test(/^intercept::history_cmd::/) | binary(history)'

//! The editor `fc` runs (task #649), measured against bash 5.3.20 on this host:
//! `${FCEDIT:-${EDITOR:-vi}}`, with `-e NAME` ahead of both, and an empty name is the next
//! one's turn (measured: with both names unset bash runs `vi` and answers `vi: command not
//! found` at rc 1).

use error_stack::Report;

use crate::error::cmd::fc::FcError;
use crate::state::ShellState;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::parse::Fc;

/// `${FCEDIT:-${EDITOR:-vi}}`, with `-e NAME` ahead of both (measured).
pub(crate) fn name(cfg: &Fc, cell: &ForkCell<ShellState>) -> Result<ShortCStr, Report<FcError>> {
    if let Some(name) = &cfg.editor {
        return Ok(name.clone());
    }
    let Ok(state) = cell.borrow() else {
        return Err(Report::new(FcError::Never));
    };
    for name in [c"FCEDIT", c"EDITOR"] {
        if let Some(value) = state
            .var_value(&ShortCStr::from(name))
            .filter(|value| !value.is_empty())
        {
            return Ok(value.clone());
        }
    }
    Ok(ShortCStr::from(c"vi"))
}
