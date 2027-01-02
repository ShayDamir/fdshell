//! The completion provider a real prompt hands the editor (task #942):
//! the engine composed from this prompt's `PATH`, pinned cwd and
//! history snapshot, built before `Seams` so no `ShellState` borrow
//! outlives the construction. `tty.rs` is already at its LoC ceiling,
//! so the build lives here, one seam like the rest.

use alloc::boxed::Box;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};

use sys::fork_cell::ForkCell;

use crate::app::AppError;
use crate::completion::Provider;
use crate::completion::engine::Engine;
use crate::state::ShellState;

/// The engine for this prompt, as data for `Seams`. `PATH` comes from
/// `var_value` — the same lookup the `PATH` search reads — falling
/// back to the search's absent-name default when unset or unreadable;
/// `history` is a fresh snapshot taken before the borrow, and `cwd`
/// is borrowed for the engine's own clones. `extras` answer after
/// the in-shell providers, in both positions, through the engine's
/// own `extra` slot — captured answers first, then the lazy
/// companion (task #946) as the live, last-resort source. No
/// supplier for captured answers or decorator-spec bytes exists
/// yet, so production passes the companion alone and `spec_input`
/// stays `&[]`: the vec and the owned spec input are the seam a
/// future supplier composes through, not a finished feed.
pub(crate) fn build(
    cell: &ForkCell<ShellState>,
    extras: Vec<Box<dyn Provider>>,
) -> Result<Box<dyn Provider>, Report<AppError>> {
    let history = crate::history::snapshot(cell);
    let state = cell.borrow().change_context(AppError::Borrow)?;
    let path = state
        .var_value(&c"PATH".into())
        .and_then(|value| value.as_bytes().ok().map(<[u8]>::to_vec))
        .unwrap_or_else(|| b"/usr/local/bin:/usr/bin:/bin".to_vec());
    Ok(Box::new(Engine::new(
        &path,
        state.cwd_fd(),
        history,
        b"",
        extras,
    )))
}

#[cfg(test)]
mod tests;
