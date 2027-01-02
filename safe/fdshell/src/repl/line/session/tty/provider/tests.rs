#![allow(clippy::unwrap_used)]

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::build;
use crate::app::AppError;
use crate::completion::NoWords;
use crate::completion::Provider;
use crate::completion::captured::Captured;
use crate::state::ShellState;
use sys::PinnedFd;
use sys::fork_cell::ForkCell;

/// The `extra` slot's stand-in in these rows: the null provider
/// answers nothing, so the engine's in-shell answers are what the
/// rows see (the real wiring passes the lazy companion, task #946).
fn no_extra() -> Vec<Box<dyn Provider>> {
    alloc::vec![Box::new(NoWords)]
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

/// A captured extra composed through `build` answers after the
/// in-shell builtin answer, in vec order: the production entry
/// point is the same composition the engine rows pin (task #949).
#[test]
fn build_puts_a_captured_answer_after_the_builtin_answer() {
    let cell = ForkCell::new(ShellState::new());
    // A nonexistent `PATH` keeps the in-shell answer to the builtins
    // alone, below the cap, so the extra answer survives the merge.
    cell.borrow_mut().unwrap().set_var(
        c"PATH".into(),
        sys::ImportedStr::shell(c"/no-such-dir-949".into()),
    );
    let captured = Captured::new(PinnedFd::new(3).unwrap(), b"captured-one\n");
    let provider = build(&cell, alloc::vec![Box::new(captured)]).unwrap();
    let found = provider.candidates(b"ec", 2, b"ec");
    assert_eq!(found.first(), Some(&b"echo ".to_vec()));
    assert_eq!(found.last(), Some(&b"captured-one".to_vec()));
}
