// mutants: --include-test fdshell --include-test loops

use crate::state::ShellState;
use alloc::vec::Vec;
use sys::fork_cell::ForkCell;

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
