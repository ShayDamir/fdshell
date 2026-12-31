#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Run pins of the `select` loop that need no stdin (task #870): the empty
//! list (with and without `in`) runs nothing at status 0. The stdin-driven
//! rows — menu bytes, bindings, EOF, readonly — are pinned end-to-end in
//! `tests/select.rs`.

use super::*;
use crate::parse::ParsedLine;
use crate::parse::select_block::SelectBlock;
use crate::state::ShellState;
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

fn block(line: &[u8]) -> SelectBlock {
    match crate::parse::parse(&stext(line)).unwrap() {
        ParsedLine::Select(block) => block,
        _ => panic!("not a select statement: {line:?}"),
    }
}

fn status(cell: &ForkCell<ShellState>) -> i32 {
    cell.borrow().unwrap().last_status.exit_code()
}

#[test]
fn an_empty_in_list_runs_nothing_at_status_zero() {
    let cell = make_cell();
    let block = block(b"select x in; do echo BODY; done");
    assert_eq!(run_select(&block, &stext(b""), &cell).unwrap(), None);
    assert_eq!(status(&cell), 0);
}

#[test]
fn no_positionals_runs_nothing_at_status_zero() {
    let cell = make_cell();
    let block = block(b"select x; do echo BODY; done");
    assert_eq!(run_select(&block, &stext(b""), &cell).unwrap(), None);
    assert_eq!(status(&cell), 0);
}
