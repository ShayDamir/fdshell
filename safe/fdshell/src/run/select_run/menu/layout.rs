// mutants: --include-test fdshell --include-test loops

//! The `select` menu's layout math and its `COLUMNS`/`PS3` reads: bash's
//! `print_select_list` column rule and `default_columns`, both re-read on
//! every print. Kept apart from the byte writers so the algorithm can be
//! pinned without a terminal.

use crate::state::ShellState;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;

/// The number of decimal digits of `n` (bash's `NUMBER_LEN`).
pub(crate) fn digits(n: usize) -> usize {
    let mut count = 1;
    let mut rest = n;
    while rest >= 10 {
        rest /= 10;
        count += 1;
    }
    count
}

/// `ceil(a / b)`, `b` never 0.
pub(crate) fn ceil_div(a: usize, b: usize) -> usize {
    a / b + usize::from(!a.is_multiple_of(b))
}

/// The `(rows, cols)` of a menu for `list_len` entries at the width
/// `cols_width` with entry width `max_elem_len`: `cols = width / max_elem_len`
/// (at least 1), `rows = ceil(list_len / cols)`, `cols = ceil(list_len /
/// rows)`; a single row of columns swaps to one entry per line.
pub(crate) fn layout(list_len: usize, cols_width: usize, max_elem_len: usize) -> (usize, usize) {
    let mut cols = cols_width / max_elem_len.max(1);
    if cols == 0 {
        cols = 1;
    }
    let mut rows = ceil_div(list_len, cols);
    cols = ceil_div(list_len, rows.max(1));
    if rows == 1 {
        rows = cols;
        cols = 1;
    }
    (rows, cols)
}

/// Skip leading whitespace without touching the byte it stops on.
fn skip_ws(data: &[u8]) -> &[u8] {
    let mut i = 0;
    while data.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    data.get(i..).unwrap_or(&[])
}

/// `COLUMNS` as `default_columns` reads it: `atoi` (leading whitespace, an
/// optional sign, then digits; non-numeric is 0), positive wins, else 80.
pub(crate) fn columns(cell: &ForkCell<ShellState>) -> usize {
    let key: sys::ShortCStr = c"COLUMNS".into();
    let value = cell.borrow().ok().and_then(|state| {
        state
            .strings
            .get(&key)
            .and_then(|imported| imported.value.as_bytes().ok())
            .map(|bytes: &[u8]| bytes.to_vec())
    });
    let Some(bytes) = value else { return 80 };
    let mut rest = skip_ws(bytes.as_slice());
    let mut negative = false;
    match rest.first() {
        Some(b'-') | Some(b'+') => {
            negative = rest.first() == Some(&b'-');
            rest = rest.get(1..).unwrap_or(&[]);
        }
        _ => {}
    }
    let mut value: i128 = 0;
    let mut any = false;
    for digit in rest.iter().take_while(|b| b.is_ascii_digit()) {
        any = true;
        value = value
            .saturating_mul(10)
            .saturating_add((*digit - b'0') as i128);
    }
    if !any || negative || value <= 0 {
        return 80;
    }
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// The `PS3` prompt, read fresh on every iteration: verbatim, unset means
/// the default `#? `, set-but-empty prints nothing.
pub(crate) fn ps3(cell: &ForkCell<ShellState>) -> Vec<u8> {
    let key: sys::ShortCStr = c"PS3".into();
    let value = cell.borrow().ok().and_then(|state| {
        state
            .strings
            .get(&key)
            .and_then(|imported| imported.value.as_bytes().ok())
            .map(|bytes: &[u8]| bytes.to_vec())
    });
    value.unwrap_or_else(|| b"#? ".to_vec())
}

/// Whether `REPLY` is set and empty — the `KSH_COMPATIBLE_SELECT` test that
/// decides whether the menu redisplayed after a body ran.
pub(crate) fn reply_is_empty(cell: &ForkCell<ShellState>) -> bool {
    let key: sys::ShortCStr = c"REPLY".into();
    cell.borrow().is_ok_and(|state| {
        state
            .strings
            .get(&key)
            .is_some_and(|imported| imported.value.is_empty())
    })
}

#[cfg(test)]
mod tests;
