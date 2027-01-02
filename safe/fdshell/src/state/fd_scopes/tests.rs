#![allow(clippy::unwrap_used)]

use super::cell::{pop_fd_scope, push_fd_scope, scoped};
use super::*;
use crate::error::cmd::CmdError;
use sys::fork_cell::ForkCell;
use sys::{Origin, Trace};

fn name(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn var(fd: sys::LocalFd) -> FdVar {
    FdVar {
        fd,
        trace: Trace::boundary(Origin::Shell),
    }
}

fn memfd() -> sys::LocalFd {
    sys::memfd::memfd_create().unwrap()
}

fn set(state: &mut ShellState, n: &str, fd: sys::LocalFd) {
    state.set_fd_var(name(n.as_bytes()), var(fd)).unwrap();
}

fn has(state: &ShellState, n: &str) -> bool {
    state.fds.contains_key(&name(n.as_bytes()))
}

/// The file description a fd names: `(dev, ino)` survives a dup, the
/// number does not — a saved binding restores as a dup, not as the
/// original number.
fn ident(fd: &sys::LocalFd) -> (u64, u64) {
    let stat = fd.fstat().unwrap();
    (stat.dev, stat.ino)
}

#[test]
fn a_binding_created_in_a_scope_dies_at_its_end() {
    let mut state = ShellState::new();
    state.begin_fd_scope();
    set(&mut state, "x", memfd());
    assert!(has(&state, "x"));
    state.end_fd_scope();
    assert!(!has(&state, "x"));
}

#[test]
fn a_rebound_name_restores_the_outer_binding() {
    let mut state = ShellState::new();
    let outer = memfd();
    let outer_ident = ident(&outer);
    set(&mut state, "x", outer);
    state.begin_fd_scope();
    set(&mut state, "x", memfd());
    assert_ne!(ident(&state.fd_var(&name(b"x")).unwrap().fd), outer_ident);
    state.end_fd_scope();
    assert_eq!(
        ident(&state.fd_var(&name(b"x")).unwrap().fd),
        outer_ident,
        "the restored binding names the outer file description"
    );
}

#[test]
fn first_touch_keeps_the_outer_value_after_two_rebinds() {
    let mut state = ShellState::new();
    let outer = memfd();
    let outer_ident = ident(&outer);
    set(&mut state, "x", outer);
    state.begin_fd_scope();
    set(&mut state, "x", memfd());
    set(&mut state, "x", memfd());
    state.end_fd_scope();
    assert_eq!(ident(&state.fd_var(&name(b"x")).unwrap().fd), outer_ident);
}

#[test]
fn a_top_level_binding_is_untouched_by_a_scope() {
    let mut state = ShellState::new();
    set(&mut state, "x", memfd());
    state.begin_fd_scope();
    set(&mut state, "y", memfd());
    state.end_fd_scope();
    assert!(has(&state, "x"));
    assert!(!has(&state, "y"));
}

#[test]
fn end_scope_without_a_scope_is_a_noop() {
    let mut state = ShellState::new();
    set(&mut state, "x", memfd());
    state.end_fd_scope();
    assert!(has(&state, "x"));
}

#[test]
fn nested_scopes_unwind_in_order() {
    let mut state = ShellState::new();
    let top = memfd();
    let top_ident = ident(&top);
    set(&mut state, "x", top);
    state.begin_fd_scope();
    set(&mut state, "x", memfd());
    let outer_ident = ident(&state.fd_var(&name(b"x")).unwrap().fd);
    state.begin_fd_scope();
    set(&mut state, "x", memfd());
    state.end_fd_scope();
    assert_eq!(ident(&state.fd_var(&name(b"x")).unwrap().fd), outer_ident);
    state.end_fd_scope();
    assert_eq!(ident(&state.fd_var(&name(b"x")).unwrap().fd), top_ident);
}

#[test]
fn an_array_binding_created_in_a_scope_dies_at_its_end() {
    let mut state = ShellState::new();
    state.begin_fd_scope();
    state
        .append_array_entry(
            &name(b"arr"),
            memfd(),
            &name(b"src"),
            Trace::boundary(Origin::Shell),
        )
        .unwrap();
    assert!(state.arrays.contains_key(&name(b"arr")));
    state.end_fd_scope();
    assert!(!state.arrays.contains_key(&name(b"arr")));
}

#[test]
fn a_rebound_array_restores_the_outer_array() {
    let mut state = ShellState::new();
    state
        .append_array_entry(
            &name(b"arr"),
            memfd(),
            &name(b"src"),
            Trace::boundary(Origin::Shell),
        )
        .unwrap();
    let outer_len = state.arrays.get(&name(b"arr")).unwrap().len();
    state.begin_fd_scope();
    state.set_empty_array(name(b"arr")).unwrap();
    assert_eq!(state.arrays.get(&name(b"arr")).unwrap().len(), 0);
    state.end_fd_scope();
    assert_eq!(state.arrays.get(&name(b"arr")).unwrap().len(), outer_len);
}

#[test]
fn a_scalar_over_an_outer_array_restores_the_array() {
    let mut state = ShellState::new();
    state
        .append_array_entry(
            &name(b"a"),
            memfd(),
            &name(b"src"),
            Trace::boundary(Origin::Shell),
        )
        .unwrap();
    state.begin_fd_scope();
    set(&mut state, "a", memfd());
    assert!(!state.arrays.contains_key(&name(b"a")));
    state.end_fd_scope();
    assert!(state.arrays.contains_key(&name(b"a")));
    assert!(!has(&state, "a"));
}

#[test]
fn an_array_over_an_outer_scalar_restores_the_scalar() {
    let mut state = ShellState::new();
    let outer = memfd();
    let outer_ident = ident(&outer);
    set(&mut state, "a", outer);
    state.begin_fd_scope();
    state
        .append_array_entry(
            &name(b"a"),
            memfd(),
            &name(b"src"),
            Trace::boundary(Origin::Shell),
        )
        .unwrap();
    // `append_array_entry` itself leaves the scalar row in place (the
    // dispatch layer refuses that shape); the scope restores both rows.
    assert!(state.arrays.contains_key(&name(b"a")));
    state.end_fd_scope();
    assert!(!state.arrays.contains_key(&name(b"a")));
    assert_eq!(ident(&state.fd_var(&name(b"a")).unwrap().fd), outer_ident);
}

#[test]
fn removing_a_rebound_name_restores_the_outer_binding() {
    let mut state = ShellState::new();
    let outer = memfd();
    let outer_ident = ident(&outer);
    set(&mut state, "x", outer);
    state.begin_fd_scope();
    set(&mut state, "x", memfd());
    state.record_fd_touch(&name(b"x")).unwrap();
    let _ = state.fds.remove(&name(b"x"));
    assert!(!has(&state, "x"));
    state.end_fd_scope();
    assert_eq!(ident(&state.fd_var(&name(b"x")).unwrap().fd), outer_ident);
}

#[test]
fn cwd_and_question_mark_are_never_scoped() {
    let mut state = ShellState::new();
    set(&mut state, "CWD", memfd());
    state.begin_fd_scope();
    set(&mut state, "CWD", memfd());
    set(&mut state, "?", memfd());
    state.end_fd_scope();
    assert!(has(&state, "CWD"), "the shell-maintained name stays");
    assert!(has(&state, "?"), "the wait-arm name stays");
}

#[test]
fn record_without_a_scope_is_a_noop() {
    let mut state = ShellState::new();
    set(&mut state, "x", memfd());
    state.record_fd_touch(&name(b"x")).unwrap();
    assert!(has(&state, "x"));
}

#[test]
fn push_pop_drive_the_state_through_the_cell() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut state = cell.borrow_mut().unwrap();
        set(&mut state, "x", memfd());
    }
    push_fd_scope(&cell).unwrap();
    {
        let mut state = cell.borrow_mut().unwrap();
        set(&mut state, "x", memfd());
    }
    pop_fd_scope(&cell).unwrap();
    assert!(cell.borrow().unwrap().fd_var(&name(b"x")).is_some());
}

#[test]
fn scoped_pops_on_success_and_on_error() {
    let cell = ForkCell::new(ShellState::new());
    let ok = scoped(&cell, || {
        let mut state = cell.borrow_mut().unwrap();
        set(&mut state, "x", memfd());
        drop(state);
        Ok::<(), Report<CmdError>>(())
    });
    assert!(ok.is_ok());
    assert!(!cell.borrow().unwrap().fd_var(&name(b"x")).is_some());
    let err: Result<(), Report<CmdError>> = scoped(&cell, || {
        let mut state = cell.borrow_mut().unwrap();
        set(&mut state, "x", memfd());
        drop(state);
        Err(Report::new(CmdError::Fd))
    });
    assert!(matches!(err.unwrap_err().current_context(), CmdError::Fd));
    assert!(!cell.borrow().unwrap().fd_var(&name(b"x")).is_some());
}
