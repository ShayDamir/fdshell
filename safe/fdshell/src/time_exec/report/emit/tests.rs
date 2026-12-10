#![allow(clippy::unwrap_used)]
use super::timeformat;
use crate::state::ShellState;
use sys::fork_cell::ForkCell;
use sys::{ImportedStr, Origin, ShortCStr, Trace};

fn cell() -> ForkCell<ShellState> {
    ForkCell::new(ShellState::new())
}

fn set_string(cell: &ForkCell<ShellState>, name: &str, value: &str) {
    let name = ShortCStr::from_vec(name.as_bytes().to_vec()).unwrap();
    let value = ShortCStr::from_vec(value.as_bytes().to_vec()).unwrap();
    cell.borrow_mut().unwrap().set_var(
        name,
        ImportedStr::new(value, Trace::boundary(Origin::Shell)),
    );
}

/// The value is read through the shared plain-name lookup, so a shell
/// assignment answers it (bash's `get_string_value` reads the variable table).
#[test]
fn timeformat_reads_the_strings_store() {
    let cell = cell();
    set_string(&cell, "TIMEFORMAT", "%R");
    assert_eq!(timeformat(&cell), Some(c"%R".into()));
}

/// The inherited environment answers too — `var_value`'s second half, the row
/// `TIMEFORMAT` takes from `env` in the integration rows.
#[test]
fn timeformat_reads_the_inherited_environ() {
    let cell = cell();
    cell.borrow_mut()
        .unwrap()
        .environ
        .push((ShortCStr::from(c"TIMEFORMAT"), ShortCStr::from(c"%R")));
    assert_eq!(timeformat(&cell), Some(c"%R".into()));
}

/// Unset answers `None` — the caller keeps the default layout.
#[test]
fn timeformat_is_none_when_unset() {
    assert_eq!(timeformat(&cell()), None);
}
