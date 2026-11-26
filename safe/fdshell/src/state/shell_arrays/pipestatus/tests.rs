#![allow(clippy::unwrap_used)]

//! The store's answers for the special array name (task #652). Every expected
//! value here is the bash 5.3.9 measurement the module doc lists, re-measured on
//! this box before pinning; the integration twin of each row lives in
//! `safe/fdshell/tests/pipestatus.rs`.

use alloc::vec;
use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::siginfo::WaitStatus;

use crate::state::ShellState;

use super::{claims, elements};

const PIPESTATUS: &[u8] = b"PIPESTATUS";

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn shell(b: &[u8]) -> ImportedStr {
    ImportedStr::shell(s(b))
}

fn elements_of(state: &ShellState, name: &[u8]) -> Vec<ShortCStr> {
    state.elements_of(&s(name))
}

/// A regular array name, so the rows below show that the special name's arms do
/// not disturb the store's own rules (`state/shell_arrays/tests.rs`).
fn with_regular(state: &mut ShellState, name: &[u8], elements: &[&[u8]]) {
    let elements = elements.iter().map(|e| shell(e)).collect::<Vec<_>>();
    state.set_str_array(&s(name), elements);
}

#[test]
fn only_the_special_name_is_claims() {
    let state = ShellState::new();
    assert!(claims(&s(PIPESTATUS)));
    assert!(state.holds_str_array(&s(PIPESTATUS)));
    assert!(!claims(&s(b"a")));
    assert!(!state.holds_str_array(&s(b"a")));
}

#[test]
fn a_single_command_is_a_one_element_pipeline() {
    // bash: `false` then `${PIPESTATUS[@]}` → `(1)`.
    let mut state = ShellState::new();
    state.record_status(WaitStatus::Exited(1));
    assert_eq!(elements(&state), vec![s(b"1")]);
    assert_eq!(state.last_status.exit_code(), 1);
}

#[test]
fn a_pipeline_renders_every_stage_in_order() {
    // bash: `true | false` → `(0 1)`, and `$?` stays the last element.
    let mut state = ShellState::new();
    state.record_pipeline_statuses(vec![WaitStatus::Exited(0), WaitStatus::Exited(1)]);
    assert_eq!(elements(&state), vec![s(b"0"), s(b"1")]);
    assert_eq!(state.last_status.exit_code(), 1);
}

#[test]
fn a_signal_death_renders_as_128_plus_n() {
    // bash: `true | bash -c 'kill -INT $$' | true` → `(0 130 0)`.
    let mut state = ShellState::new();
    state.record_pipeline_statuses(vec![
        WaitStatus::Exited(0),
        WaitStatus::Signaled(2),
        WaitStatus::Exited(0),
    ]);
    assert_eq!(elements(&state), vec![s(b"0"), s(b"130"), s(b"0")]);
    assert_eq!(state.last_status.exit_code(), 0);
}

#[test]
fn the_single_status_door_empties_the_prefix() {
    // bash regenerates the array after every command, so the command after a
    // pipeline answers one element — the funnel keeps the two fields in step.
    let mut state = ShellState::new();
    state.record_pipeline_statuses(vec![WaitStatus::Exited(0), WaitStatus::Exited(1)]);
    state.record_status(WaitStatus::Exited(3));
    assert_eq!(elements(&state), vec![s(b"3")]);
}

#[test]
fn an_empty_pipeline_list_records_nothing() {
    // No stage ran, so neither field moves; the fresh shell's own seed is `0`.
    let mut state = ShellState::new();
    state.record_pipeline_statuses(vec![WaitStatus::Exited(4)]);
    state.record_pipeline_statuses(Vec::new());
    assert_eq!(elements(&state), vec![s(b"4")]);
    assert_eq!(state.last_status.exit_code(), 4);
}

#[test]
fn the_readers_answer_the_name_and_the_writers_drop_it() {
    // bash: `PIPESTATUS=(a b)`, `PIPESTATUS[0]=9`, `PIPESTATUS+=(7)` and
    // `PIPESTATUS=x` are all rc 0, silent, and land nowhere.
    let mut state = ShellState::new();
    state.record_status(WaitStatus::Exited(1));
    let wanted = vec![s(b"1")];
    let elements_in = vec![shell(b"a"), shell(b"b")];
    state.set_str_array(&s(PIPESTATUS), elements_in);
    state.append_str_array(&s(PIPESTATUS), vec![shell(b"7")]);
    state.set_str_element(&s(PIPESTATUS), 0, shell(b"9"));
    state.set_var(s(PIPESTATUS), shell(b"x"));
    assert_eq!(elements(&state), wanted);

    let mut regular = ShellState::new();
    with_regular(&mut regular, b"a", &[b"1", b"2"]);
    assert_eq!(elements_of(&regular, b"a"), vec![s(b"1"), s(b"2")]);
}

#[test]
fn unset_takes_nothing_away_from_the_name() {
    // bash: `unset PIPESTATUS` is rc 0 and the name keeps answering.
    let mut state = ShellState::new();
    state.record_status(WaitStatus::Exited(2));
    state.unset_var(&s(PIPESTATUS));
    assert_eq!(elements(&state), vec![s(b"2")]);
    assert!(state.holds_str_array(&s(PIPESTATUS)));
}

#[test]
fn an_out_of_range_element_stays_unanswered() {
    // bash answers element 0 for the bare name and bails on `[9]` under `set -u`;
    // the store has nothing at that index either way.
    let mut state = ShellState::new();
    state.record_pipeline_statuses(vec![WaitStatus::Exited(0), WaitStatus::Exited(1)]);
    assert_eq!(state.str_element(&s(PIPESTATUS), 0), None);
    assert_eq!(elements_of(&state, PIPESTATUS).get(9).cloned(), None);
    assert_eq!(
        elements_of(&state, PIPESTATUS).first().cloned(),
        Some(s(b"0"))
    );
}
