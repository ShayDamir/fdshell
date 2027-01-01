// mutants: --include-test fdshell --include-test loops

//! The `select` menu's layout math and its `COLUMNS`/`PS3` reads: bash's
//! `print_select_list` column rule and `default_columns`, both re-read on
//! every print. Kept apart from the byte writers so the algorithm can be
//! pinned without a terminal.

#[cfg(test)]
use alloc::vec::Vec;

mod reads;

pub(crate) use reads::{columns, ps3, reply_is_empty};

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

#[cfg(test)]
mod tests;
