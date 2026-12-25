#![allow(clippy::unwrap_used)]
use alloc::vec;
use alloc::vec::Vec;

use super::cell::{pop_frame, push_frame};
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, ShortCStr};

use crate::error::cmd::CmdError;
use crate::intercept::getopts::DEFAULT_OPTIND;
use crate::state::ShellState;

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn set(state: &mut ShellState, name: &ShortCStr, value: &ShortCStr) {
    state.set_var(name.clone(), ImportedStr::shell(value.clone()));
}

fn strings(state: &ShellState, name: &ShortCStr) -> Option<ShortCStr> {
    state.strings.get(name).map(|v| v.value.clone())
}

fn shell(b: &[u8]) -> ImportedStr {
    ImportedStr::shell(s(b))
}

fn exports(state: &ShellState, name: &ShortCStr) -> Option<ShortCStr> {
    state
        .exports
        .get(name)
        .and_then(Option::as_ref)
        .map(|v| v.value.clone())
}

fn shadow(state: &mut ShellState, name: &ShortCStr) {
    state.shadow(name).unwrap();
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

#[test]
fn begin_shadow_end_restores_strings() {
    let mut state = ShellState::new();
    set(&mut state, &s(b"v"), &s(b"pre"));
    state.begin_frame();
    shadow(&mut state, &s(b"v"));
    set(&mut state, &s(b"v"), &s(b"1"));
    assert_eq!(strings(&state, &s(b"v")), Some(s(b"1")));
    state.end_frame();
    assert_eq!(strings(&state, &s(b"v")), Some(s(b"pre")));
}

#[test]
fn first_touch_keeps_the_caller_value() {
    let mut state = ShellState::new();
    set(&mut state, &s(b"v"), &s(b"pre"));
    state.begin_frame();
    shadow(&mut state, &s(b"v"));
    set(&mut state, &s(b"v"), &s(b"1"));
    shadow(&mut state, &s(b"v"));
    set(&mut state, &s(b"v"), &s(b"2"));
    state.end_frame();
    assert_eq!(strings(&state, &s(b"v")), Some(s(b"pre")));
}

#[test]
fn shadow_answers_first_touch_only() {
    // Task #776: `local NAME+=…` reads the first-touch answer to tell a
    // fresh local (append to nothing) from an already-shadowed one.
    let mut state = ShellState::new();
    state.begin_frame();
    assert!(state.shadow(&s(b"v")).unwrap());
    assert!(!state.shadow(&s(b"v")).unwrap());
}

#[test]
fn declare_form_removes_the_value_and_restores_it() {
    let mut state = ShellState::new();
    set(&mut state, &s(b"v"), &s(b"pre"));
    state.begin_frame();
    shadow(&mut state, &s(b"v"));
    // The declare form (`local v`) leaves the name unset for the call.
    let _ = state.strings.remove(&s(b"v"));
    assert_eq!(strings(&state, &s(b"v")), None);
    state.end_frame();
    assert_eq!(strings(&state, &s(b"v")), Some(s(b"pre")));
}

#[test]
fn exports_are_restored() {
    let mut state = ShellState::new();
    state
        .exports
        .insert(s(b"E"), Some(ImportedStr::shell(s(b"env"))));
    state.begin_frame();
    shadow(&mut state, &s(b"E"));
    state
        .exports
        .insert(s(b"E"), Some(ImportedStr::shell(s(b"loc"))));
    state.end_frame();
    assert_eq!(exports(&state, &s(b"E")), Some(s(b"env")));
    assert_eq!(state.exports.len(), 1);
}

#[test]
fn ifs_restored_after_local_ifs() {
    let mut state = ShellState::new();
    let caller_ifs = state.ifs.clone();
    state.begin_frame();
    shadow(&mut state, &s(b"IFS"));
    set(&mut state, &s(b"IFS"), &s(b":"));
    assert_eq!(state.ifs, s(b":"));
    state.end_frame();
    assert_eq!(state.ifs, caller_ifs);
}

/// The counter is a **field** like the split set: the entry comes back on its
/// own, so without `old_optind` the field is what leaks (task #593).
#[test]
fn a_local_optind_restores_the_counter() {
    let mut state = ShellState::new();
    let caller_counter = state.optind;
    state.optchar = 2; // mid-cluster, before the call (task #590)
    state.begin_frame();
    shadow(&mut state, &s(b"OPTIND"));
    set(&mut state, &s(b"OPTIND"), &s(b"3"));
    assert_eq!(caller_counter, DEFAULT_OPTIND, "the startup seed");
    assert_eq!(state.optind, 3, "set_var synced it inside the call");
    state.end_frame();
    assert_eq!(
        state.optind, caller_counter,
        "the frame writes the field back"
    );
    assert_eq!(strings(&state, &s(b"OPTIND")), Some(s(b"1")));
    // The **asymmetry** (task #590 §3.2, measured on bash 5.3.9): the cursor is
    // scan state, not a store mirror — the frame restores the counter but never
    // the cursor, which only the OPTIND setter resets (the caller's scan resumes
    // mid-cluster after the call: `set -- -ab x`, report `a`, call, resume `b`).
    assert_eq!(
        state.optchar, 0,
        "the frame leaves the cursor where the setter put it"
    );
}

#[test]
fn first_touch_keeps_the_caller_counter() {
    let mut state = ShellState::new();
    set(&mut state, &s(b"OPTIND"), &s(b"pre"));
    let caller_counter = state.optind;
    state.optchar = 2; // mid-cluster, before the call (task #590)
    state.begin_frame();
    shadow(&mut state, &s(b"OPTIND"));
    set(&mut state, &s(b"OPTIND"), &s(b"3"));
    shadow(&mut state, &s(b"OPTIND"));
    set(&mut state, &s(b"OPTIND"), &s(b"4"));
    state.end_frame();
    assert_eq!(
        state.optind, caller_counter,
        "the first touch recorded the caller's value"
    );
    assert_eq!(strings(&state, &s(b"OPTIND")), Some(s(b"pre")));
    // The cursor never enters the frame (task #590 §3.2): the frame records the
    // counter on the first touch, never the cursor — what the OPTIND setter left
    // is what the caller keeps.
    assert_eq!(state.optchar, 0, "the frame never carried the cursor");
}

#[test]
fn nested_frames_unwind_in_order() {
    let mut state = ShellState::new();
    set(&mut state, &s(b"z"), &s(b"top"));
    state.begin_frame();
    shadow(&mut state, &s(b"z"));
    set(&mut state, &s(b"z"), &s(b"outer"));
    state.begin_frame();
    shadow(&mut state, &s(b"z"));
    set(&mut state, &s(b"z"), &s(b"inner"));
    state.end_frame();
    assert_eq!(strings(&state, &s(b"z")), Some(s(b"outer")));
    state.end_frame();
    assert_eq!(strings(&state, &s(b"z")), Some(s(b"top")));
}

#[test]
fn end_frame_without_frame_is_a_noop() {
    let mut state = ShellState::new();
    set(&mut state, &s(b"v"), &s(b"pre"));
    state.end_frame();
    assert_eq!(strings(&state, &s(b"v")), Some(s(b"pre")));
    assert!(!state.in_frame());
    assert!(state.local_names().is_empty());
}

#[test]
fn shadow_without_frame_is_never() {
    let mut state = ShellState::new();
    match state.shadow(&s(b"v")) {
        Ok(_) => panic!("shadow outside a frame must fail"),
        Err(report) => assert!(matches!(report.current_context(), CmdError::Never)),
    }
}

#[test]
fn in_frame_tracks_the_frame_stack() {
    let mut state = ShellState::new();
    assert!(!state.in_frame());
    state.begin_frame();
    assert!(state.in_frame());
    state.begin_frame();
    shadow(&mut state, &s(b"v"));
    shadow(&mut state, &s(b"w"));
    // `local_names` reports the innermost frame only.
    let names = state.local_names();
    assert_eq!(names.len(), 2);
    assert!(names.iter().any(|n| n.eq_bytes(b"v")));
    state.end_frame();
    assert!(state.local_names().is_empty());
    state.end_frame();
    assert!(!state.in_frame());
}

#[test]
fn push_pop_frame_drive_the_state_through_the_cell() {
    let cell = make_cell();
    set(&mut cell.borrow_mut().unwrap(), &s(b"v"), &s(b"pre"));
    push_frame(&cell).unwrap();
    let mut state = cell.borrow_mut().unwrap();
    shadow(&mut state, &s(b"v"));
    set(&mut state, &s(b"v"), &s(b"1"));
    drop(state);
    pop_frame(&cell).unwrap();
    assert_eq!(strings(&cell.borrow().unwrap(), &s(b"v")), Some(s(b"pre")));
}

/// The **array store** rides the same frame (task #532): `local` scopes it with
/// the string, and the call's return puts the caller's array back — the third
/// store a save/restore frame must carry (LESSONS: "A save/restore frame must
/// carry").
#[test]
fn begin_shadow_end_restores_the_array_store() {
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.begin_frame();
    shadow(&mut state, &s(b"a"));
    state.remove_str_array(&s(b"a"));
    assert!(!state.holds_str_array(&s(b"a")));
    state.end_frame();
    assert_eq!(
        state.elements_of(&s(b"a")),
        vec![s(b"1"), s(b"2")],
        "the caller's array comes back"
    );
}

#[test]
fn a_name_with_no_array_restores_to_no_array() {
    // The mirror half: a name the store never held stays out of it after the
    // frame ends (the declare form's `None`).
    let mut state = ShellState::new();
    set(&mut state, &s(b"v"), &s(b"pre"));
    state.begin_frame();
    shadow(&mut state, &s(b"v"));
    state.set_str_array(&s(b"v"), vec![shell(b"x")]);
    state.end_frame();
    assert!(!state.holds_str_array(&s(b"v")));
}

/// The **environ** row rides the same frame (task #792): an array write
/// retires it inside the call, and `end_frame` puts the inherited row back.
fn environ_row(state: &ShellState, name: &[u8]) -> Vec<ShortCStr> {
    state
        .environ
        .iter()
        .filter(|(k, _)| k.eq_bytes(name))
        .map(|(_, v)| v.clone())
        .collect()
}

#[test]
fn begin_shadow_end_restores_the_environ_row() {
    let mut state = ShellState::new();
    state.environ.retain(|(k, _)| !k.eq_bytes(b"FOO"));
    state.environ.push((s(b"FOO"), s(b"bar")));
    state.environ.push((s(b"OTHER"), s(b"keep")));
    state.begin_frame();
    shadow(&mut state, &s(b"FOO"));
    state.set_str_array(&s(b"FOO"), Vec::new());
    assert!(environ_row(&state, b"FOO").is_empty());
    assert_eq!(state.var_value(&s(b"FOO")), None);
    state.end_frame();
    assert_eq!(environ_row(&state, b"FOO"), vec![s(b"bar")]);
    assert_eq!(state.var_value(&s(b"FOO")), Some(s(b"bar")));
    assert_eq!(
        environ_row(&state, b"OTHER"),
        vec![s(b"keep")],
        "restore drops only the shadowed name's rows"
    );
}

#[test]
fn a_name_with_no_environ_row_restores_to_no_row() {
    // The mirror half: a local array write over a name with no inherited
    // row must not invent one on return.
    let mut state = ShellState::new();
    state.environ.retain(|(k, _)| !k.eq_bytes(b"FOO"));
    state.begin_frame();
    shadow(&mut state, &s(b"FOO"));
    state.set_str_array(&s(b"FOO"), vec![shell(b"x")]);
    state.end_frame();
    assert!(environ_row(&state, b"FOO").is_empty());
    assert!(!state.holds_str_array(&s(b"FOO")));
}

#[test]
fn first_touch_keeps_the_callers_array() {
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1")]);
    state.begin_frame();
    shadow(&mut state, &s(b"a"));
    state.set_str_element(&s(b"a"), 0, shell(b"2"));
    shadow(&mut state, &s(b"a"));
    state.set_str_element(&s(b"a"), 0, shell(b"3"));
    state.end_frame();
    assert_eq!(state.elements_of(&s(b"a")), vec![s(b"1")]);
}
