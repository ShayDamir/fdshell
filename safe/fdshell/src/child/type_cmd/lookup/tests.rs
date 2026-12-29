#![allow(clippy::unwrap_used)]

use alloc::ffi::CString;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::{Answer, Arm, what_runs};

/// The store's record for a body, with no definition redirections.
fn stored(body: &'static core::ffi::CStr) -> StoredFunction {
    StoredFunction {
        body: ShortCStr::from(body),
        redirects: alloc::vec::Vec::new(),
    }
}
use crate::state::functions::StoredFunction;
use crate::state::{HashPin, ShellState};

const FULL: &[Arm] = &[
    Arm::Alias,
    Arm::Function,
    Arm::Keyword,
    Arm::Dispatch,
    Arm::FdVariable,
    Arm::Path,
];

const COMMAND: &[Arm] = &[Arm::Function, Arm::Keyword, Arm::Dispatch, Arm::Path];

fn lookup(state: &ShellState, arms: &[Arm], name: &str) -> Option<Answer> {
    let name = CString::new(name).unwrap();
    what_runs(&name, state, arms).unwrap()
}

#[test]
fn the_full_set_answers_every_arm_in_order() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut st = cell.borrow_mut().unwrap();
        st.aliases
            .insert(ShortCStr::from(c"both"), ShortCStr::from(c"echo"));
        st.functions
            .insert(ShortCStr::from(c"both"), stored(c"true"));
        st.hash_table.insert(
            ShortCStr::from(c"hashhit"),
            HashPin::name_only(ShortCStr::from(c"/bin/sh")),
        );
    }
    let state = cell.borrow().unwrap();
    assert!(matches!(
        lookup(&state, FULL, "both"),
        Some(Answer::Alias(_))
    ));
    assert!(matches!(lookup(&state, FULL, "if"), Some(Answer::Keyword)));
    assert!(matches!(
        lookup(&state, FULL, "echo"),
        Some(Answer::Builtin)
    ));
    assert!(matches!(
        lookup(&state, FULL, "hashhit"),
        Some(Answer::Path(_))
    ));
    assert!(lookup(&state, FULL, "definitely_not_xyz").is_none());
}

#[test]
fn the_command_set_excludes_the_alias_and_variable_arms() {
    let cell = ForkCell::new(ShellState::new());
    {
        let (fd, _wr) = sys::pipe::pipe2(0).unwrap();
        let mut st = cell.borrow_mut().unwrap();
        st.aliases
            .insert(ShortCStr::from(c"ll"), ShortCStr::from(c"echo"));
        st.fds.insert(
            ShortCStr::from(c"myfd"),
            crate::state::FdVar {
                fd,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    let state = cell.borrow().unwrap();
    assert!(lookup(&state, COMMAND, "ll").is_none());
    assert!(lookup(&state, COMMAND, "myfd").is_none());
}

#[test]
fn the_command_set_answers_its_own_arms() {
    let cell = ForkCell::new(ShellState::new());
    {
        let mut st = cell.borrow_mut().unwrap();
        st.functions
            .insert(ShortCStr::from(c"myfunc"), stored(c"true"));
        st.hash_table.insert(
            ShortCStr::from(c"hashhit"),
            HashPin::name_only(ShortCStr::from(c"/bin/sh")),
        );
    }
    let state = cell.borrow().unwrap();
    assert!(matches!(
        lookup(&state, COMMAND, "myfunc"),
        Some(Answer::Function)
    ));
    assert!(matches!(
        lookup(&state, COMMAND, "if"),
        Some(Answer::Keyword)
    ));
    assert!(matches!(
        lookup(&state, COMMAND, "echo"),
        Some(Answer::Builtin)
    ));
    assert!(matches!(
        lookup(&state, COMMAND, "hashhit"),
        Some(Answer::Path(_))
    ));
}

#[test]
fn an_arm_set_orders_what_it_includes() {
    let cell = ForkCell::new(ShellState::new());
    {
        let (fd, _wr) = sys::pipe::pipe2(0).unwrap();
        let mut st = cell.borrow_mut().unwrap();
        st.fds.insert(
            ShortCStr::from(c"sh"),
            crate::state::FdVar {
                fd,
                trace: sys::Trace::boundary(sys::Origin::Shell),
            },
        );
    }
    let state = cell.borrow().unwrap();
    assert!(matches!(
        lookup(&state, FULL, "sh"),
        Some(Answer::FdVariable)
    ));
    assert!(matches!(
        lookup(&state, COMMAND, "sh"),
        Some(Answer::Path(_))
    ));
}
