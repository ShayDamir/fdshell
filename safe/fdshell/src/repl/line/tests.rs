#![allow(clippy::unwrap_used)]

use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// A shell state with the cached `interactive` flag the gate reads — the
/// data the prompt layer seeds from the `is_tty` syscall, so the gate is
/// pinnable in-process (LESSONS: caching a syscall's answer moves the
/// branch into data).
fn cell(interactive: bool) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = interactive;
    cell
}

#[test]
fn is_tty_answers_the_cached_interactive_flag() {
    // Task #799, CATCHING_MUTANTS rule 33: the pin protects the cached-flag
    // contract; the program-level degrade road (#807) is untouched.
    assert!(!super::is_tty(&cell(false)).unwrap());
    assert!(super::is_tty(&cell(true)).unwrap());
}
