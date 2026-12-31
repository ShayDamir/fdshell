#![allow(clippy::unwrap_used)]

use alloc::vec;
use alloc::vec::Vec;
use core::ffi::CStr;

use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ShortCStr};

/// The name the hook reads, spelled as bash does.
fn name() -> &'static CStr {
    c"PROMPT_COMMAND"
}

/// A state with the cached `interactive` flag the gate reads — the data `seed_state`
/// seeds from the `is_tty` syscall, so the gate is pinnable in-process (LESSONS:
/// caching a syscall's answer moves the branch into data).
fn cell(interactive: bool) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = interactive;
    cell
}

/// The scalar form, in the store an assignment lands in.
fn set(cell: &ForkCell<ShellState>, value: &'static CStr) {
    cell.borrow_mut()
        .unwrap()
        .set_var(ShortCStr::from(name()), ImportedStr::shell(value.into()));
}

/// The array form: `name=(w1 w2 …)`, one element per word, indices from 0.
fn set_array(cell: &ForkCell<ShellState>, elements: Vec<&'static CStr>) {
    let name = ShortCStr::from(name());
    let elements = elements
        .into_iter()
        .map(|element| ImportedStr::shell(element.into()))
        .collect();
    cell.borrow_mut().unwrap().set_str_array(&name, elements);
}

/// One element written by `name[idx]=value`.
fn set_element(cell: &ForkCell<ShellState>, index: usize, value: &'static CStr) {
    let name = ShortCStr::from(name());
    cell.borrow_mut().unwrap().set_str_element(
        &name,
        index as i64,
        ImportedStr::shell(value.into()),
    );
}

/// The hook's answer: the values it will run, in the order it will run them.
fn pending(cell: &ForkCell<ShellState>) -> Vec<ShortCStr> {
    super::pending(cell).unwrap()
}

fn s(bytes: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(bytes.to_vec()).unwrap()
}

#[test]
fn unset_answers_nothing() {
    // No values, so nothing runs: the whole hook is a no-op until someone sets the
    // name, and no fork is paid for it.
    assert_eq!(pending(&cell(true)), Vec::<ShortCStr>::new());
}

#[test]
fn a_set_empty_value_answers_nothing() {
    // bash requires a *non-null* value, and measures the consequence: `PROMPT_COMMAND=''`
    // runs nothing and leaves `$?` alone (bash 5.3.9, this box, 2026-11-26). Dropping the
    // empty value here is what keeps that no-fork promise.
    let cell = cell(true);
    set(&cell, c"");
    assert_eq!(pending(&cell), Vec::<ShortCStr>::new());
}

#[test]
fn the_scalar_form_is_the_plain_string() {
    // The scalar is one value, verbatim, exactly as if it had been typed on the command
    // line — bash runs the same string, and it is the bridge's index 0 below.
    let cell = cell(true);
    set(&cell, c"echo a");
    assert_eq!(pending(&cell), vec![s(b"echo a")]);
}

#[test]
fn the_array_form_is_index_order() {
    // bash runs the elements "in numeric order", one command list each (measured: two
    // elements print in the order they were assigned).
    let cell = cell(true);
    set_array(&cell, vec![c"echo a", c"echo b"]);
    assert_eq!(pending(&cell), vec![s(b"echo a"), s(b"echo b")]);
}

#[test]
fn the_scalar_is_index_zero_of_the_array() {
    // Task #422's one namespace, applied to the hook: a scalar assignment writes element
    // 0, so `PROMPT_COMMAND='echo a'` then `PROMPT_COMMAND[1]='echo b'` runs the scalar
    // first (bash measures the same order).
    let cell = cell(true);
    set(&cell, c"echo a");
    set_element(&cell, 1, c"echo b");
    assert_eq!(pending(&cell), vec![s(b"echo a"), s(b"echo b")]);
}

#[test]
fn a_sparse_store_answers_only_its_elements() {
    // The store is sparse (task #422): with no scalar behind it there is no index 0 to
    // bridge, so the hook runs exactly what is there.
    let cell = cell(true);
    set_element(&cell, 1, c"echo b");
    assert_eq!(pending(&cell), vec![s(b"echo b")]);
}

#[test]
fn an_empty_element_runs_nothing() {
    // The non-null rule per element (measured against bash: an empty element contributes
    // no run, the neighbours run in their own order), so the list answers its two
    // non-null elements.
    let cell = cell(true);
    set_array(&cell, vec![c"echo a", c"", c"echo c"]);
    assert_eq!(pending(&cell), vec![s(b"echo a"), s(b"echo c")]);
}

#[test]
fn the_gate_is_the_cached_interactive_flag() {
    // Off a terminal the hook does not run at all — bash's `bash -c` gives the same
    // silence, and the pty row of this name runs the same pair end to end.
    assert_eq!(pending(&cell(false)), Vec::<ShortCStr>::new());
    let cell = cell(false);
    set(&cell, c"echo a");
    assert_eq!(pending(&cell), Vec::<ShortCStr>::new());
}

#[test]
fn promptvars_does_not_gate_the_hook() {
    // The hook is *executed*, not expanded, so the shopt that gates the prompt's
    // expansion leaves it alone (measured on bash: with `promptvars` off the hook still
    // runs while `PS1` draws its stored text). The answer is the same on both sides.
    let cell = cell(true);
    set(&cell, c"echo a");
    assert_eq!(pending(&cell), vec![s(b"echo a")]);
    cell.borrow_mut().unwrap().options &= !crate::options::PROMPTVARS;
    assert_eq!(pending(&cell), vec![s(b"echo a")]);
}
