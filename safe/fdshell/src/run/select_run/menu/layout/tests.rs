#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Pins of the `select` menu layout (task #870): bash's `print_select_list`
//! algorithm — `cols = COLS / max_elem_len` (at least 1), `rows = ceil`,
//! the `rows == 1` swap to one entry per line — and the `COLUMNS`/`PS3`
//! reads. The byte stream itself is pinned end-to-end in
//! `tests/select.rs`; here the layout math is the oracle.

use super::*;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;

fn make_cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn set(cell: &ForkCell<ShellState>, name: &str, value: &[u8]) {
    let key = sys::ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
    let val = sys::ShortCStr::from_vec(value.to_vec()).unwrap();
    cell.borrow_mut()
        .unwrap()
        .set_var(key, sys::ImportedStr::shell(val));
}

#[test]
fn digits_counts_decimal_digits() {
    assert_eq!(digits(9), 1);
    assert_eq!(digits(10), 2);
    assert_eq!(digits(99), 2);
    assert_eq!(digits(100), 3);
    assert_eq!(digits(999), 3);
    assert_eq!(digits(1000), 4);
    assert_eq!(digits(99_999), 5);
    assert_eq!(digits(100_000), 6);
}

#[test]
fn ceil_div_rounds_up() {
    assert_eq!(ceil_div(30, 8), 4);
    assert_eq!(ceil_div(32, 8), 4);
    assert_eq!(ceil_div(2, 13), 1);
    assert_eq!(ceil_div(1, 1), 1);
}

#[test]
fn layout_follows_bashs_column_rule() {
    // 30 items, max_elem_len = 3 + 2 + 2 + 2 = 9 (item "i30", 2-digit index).
    assert_eq!(layout(30, 80, 9), (4, 8));
    assert_eq!(layout(30, 40, 9), (8, 4));
    assert_eq!(layout(30, 120, 9), (3, 10));
    // A short list fits in one row of columns: the swap makes it one column.
    assert_eq!(layout(2, 80, 6), (2, 1));
    assert_eq!(layout(11, 100, 7), (11, 1));
    // A width narrower than one entry still gets one column.
    assert_eq!(layout(5, 4, 8), (5, 1));
}

#[test]
fn columns_defaults_to_80_when_unset() {
    assert_eq!(columns(&make_cell()), 80);
}

#[test]
fn columns_reads_the_variable_like_atoi() {
    for (value, want) in [
        (b"40".as_slice(), 40usize),
        (b"  40".as_slice(), 40),
        (b"+40".as_slice(), 40),
        (b"40x".as_slice(), 40),
        (b"0".as_slice(), 80),
        (b"-5".as_slice(), 80),
        (b"abc".as_slice(), 80),
        (b"".as_slice(), 80),
        (b"  ".as_slice(), 80),
    ] {
        let cell = make_cell();
        set(&cell, "COLUMNS", value);
        assert_eq!(columns(&cell), want, "COLUMNS={value:?}");
    }
}

#[test]
fn ps3_defaults_and_reads_fresh() {
    let cell = make_cell();
    assert_eq!(ps3(&cell), b"#? ".to_vec());
    set(&cell, "PS3", b"pick: ");
    assert_eq!(ps3(&cell), b"pick: ".to_vec());
    set(&cell, "PS3", b"");
    assert_eq!(ps3(&cell), Vec::new());
}

#[test]
fn reply_is_empty_tracks_the_variable() {
    let cell = make_cell();
    assert!(!reply_is_empty(&cell));
    set(&cell, "REPLY", b"");
    assert!(reply_is_empty(&cell));
    set(&cell, "REPLY", b"1");
    assert!(!reply_is_empty(&cell));
}
