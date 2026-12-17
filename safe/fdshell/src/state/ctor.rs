//! The shell state's **construction** (task #439): the two entry points of
//! [`ShellState::new`] live here so the seed is one list with one owner — the
//! field-by-field literal itself is [`build`]'s, and its three computed seeds are
//! [`seeds`]'s. The struct and its default `IFS` stay with [`super`].

// mutants: -C --lib -- -E 'test(/^state::/)'

mod build;
pub(in crate::state) mod seeds;

use super::ShellState;

impl ShellState {
    /// The fresh shell. Every field's seed is spelled out once, in [`build`].
    pub fn new() -> Self {
        build::build()
    }
}

impl Default for ShellState {
    fn default() -> Self {
        Self::new()
    }
}
