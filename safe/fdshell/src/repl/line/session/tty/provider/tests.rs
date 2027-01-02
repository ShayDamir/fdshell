#![allow(clippy::unwrap_used)]

use alloc::boxed::Box;

use super::build;
use crate::app::AppError;
use crate::completion::NoWords;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

/// The `extra` slot's stand-in in these rows: the null provider
/// answers nothing, so the engine's in-shell answers are what the
/// rows see (the real wiring passes the lazy companion, task #946).
fn no_extra() -> Box<dyn crate::completion::Provider> {
    Box::new(NoWords)
}

/// An absent `PATH` falls back to the search default instead of erroring:
/// the engine still answers from its builtins, so the fallback is a
/// working provider, not a degraded one (task #942).
#[test]
fn build_without_path_uses_the_default_search_list() {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().unset_var(&c"PATH".into());
    let provider = build(&cell, no_extra()).unwrap();
    assert!(
        provider
            .candidates(b"ec", 2, b"ec")
            .contains(&b"echo ".to_vec()),
        "the builtin answers through the fallback PATH"
    );
}

/// A contended borrow makes the build report `AppError::Borrow`: the
/// history snapshot degrades to empty under the same contention, but the
/// state borrow the engine is built from is not optional.
#[test]
fn build_reports_the_borrow_when_the_cell_is_exclusively_held() {
    let cell = ForkCell::new(ShellState::new());
    let _held = cell.borrow_mut().unwrap();
    let Err(err) = build(&cell, no_extra()) else {
        panic!("a contended borrow must error, not build a provider");
    };
    assert!(matches!(err.current_context(), AppError::Borrow));
}
