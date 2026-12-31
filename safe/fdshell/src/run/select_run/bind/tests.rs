#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Pins of the `select` bindings (task #870): `REPLY` first, then the
//! variable, each refusing a readonly name (reported, no write).

use super::*;
use crate::parse::select_block::SelectBlock;
use crate::state::ShellState;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;
use sys::{Origin, Position, ScriptText};

fn stext(bytes: &[u8]) -> ScriptText {
    ScriptText::new(
        sys::ShortCStr::from_vec(bytes.to_vec()).unwrap(),
        Position::new(1, 1),
        Origin::Shell,
    )
}

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn var(cell: &ForkCell<ShellState>, name: &str) -> Option<sys::ShortCStr> {
    let key = sys::ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
    cell.borrow()
        .unwrap()
        .strings
        .get::<sys::ShortCStr>(&key)
        .map(|s| s.value.clone())
}

fn block(name: &[u8]) -> SelectBlock {
    SelectBlock {
        var: sys::ShortCStr::from_vec(name.to_vec()).unwrap(),
        words: Vec::new(),
        words_mask: Vec::new(),
        words_span: Vec::new(),
        words_quoted: Vec::new(),
        body: stext(b":"),
        redirects: Vec::new(),
        words_default_to_positional: false,
    }
}

#[test]
fn reply_binds_verbatim() {
    let cell = make_cell();
    assert!(bind_reply(b" 01 ", &stext(b""), &cell).unwrap());
    assert!(var(&cell, "REPLY").is_some_and(|v| v.eq_bytes(b" 01 ")));
}

#[test]
fn reply_refusal_reports_and_does_not_write() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.mark_readonly(&c"REPLY".into());
    }
    assert!(!bind_reply(b"1", &stext(b""), &cell).unwrap());
    assert!(var(&cell, "REPLY").is_none());
}

#[test]
fn var_binds_the_selection() {
    let cell = make_cell();
    assert!(bind_var(&block(b"x"), b"a", &stext(b""), &cell).unwrap());
    assert!(var(&cell, "x").is_some_and(|v| v.eq_bytes(b"a")));
}

#[test]
fn var_refusal_reports_and_does_not_write() {
    let cell = make_cell();
    {
        let mut state = cell.borrow_mut().unwrap();
        state.mark_readonly(&c"x".into());
    }
    assert!(!bind_var(&block(b"x"), b"a", &stext(b""), &cell).unwrap());
    assert!(var(&cell, "x").is_none());
}

#[test]
fn a_nul_in_the_line_is_the_read_site_error() {
    let cell = make_cell();
    assert!(bind_reply(b"a\0b", &stext(b""), &cell).is_err());
    assert!(bind_var(&block(b"x"), b"a\0b", &stext(b""), &cell).is_err());
}
