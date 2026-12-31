#![allow(clippy::unwrap_used)]

use super::emit;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

#[test]
fn emit_falls_back_to_the_default_prefix_when_the_cell_is_borrowed() {
    // Holding a `borrow_mut` makes `resolve_ps4`'s first borrow fail, so
    // `emit` takes the `Err(_)` arm and draws the default `+ ` prefix
    // instead of erroring. The line itself goes to stderr; the pin is
    // that the fallback is silent and the call returns normally.
    let cell = ForkCell::new(ShellState::new());
    let _held = cell.borrow_mut().unwrap();
    emit(b"echo", &[], &cell);
}
