// mutants: --include-test fdshell --include-test loops

//! The `select` choice read and its interpretation: one line from stdin
//! (via the `read` putback machinery), then bash's `valid_number` rule —
//! `strtoimax` semantics: leading and trailing whitespace allowed, an
//! optional sign, digits only, overflow invalid. A valid number in
//! `1..=len` selects its word; any other non-empty line selects the empty
//! string (the body still runs); a zero-byte line and EOF are handled by
//! the caller, not here.

use alloc::vec::Vec;

use crate::error::cmd::CmdError;
use crate::intercept::read::line::LineEnd;
use crate::intercept::read::stdin_line;
use crate::state::ShellState;
use error_stack::Report;
use sys::ImportedStr;
use sys::fork_cell::ForkCell;

/// One choice read: the line's bytes and how the line ended. A read error
/// propagates as the `read` site's report.
pub(super) fn read_choice(
    cell: &ForkCell<ShellState>,
) -> Result<(Vec<u8>, LineEnd), Report<CmdError>> {
    stdin_line::read_stdin_line(cell)
}

/// The word a non-empty choice selects, or the empty string for an invalid
/// or out-of-range number. The caller binds `REPLY` from the raw line first;
/// this runs only when the line is non-empty and not EOF.
pub(super) fn selection(data: &[u8], words: &[ImportedStr]) -> Vec<u8> {
    match parse_number(data) {
        Some(n) if (1..=words.len()).contains(&n) => words
            .get(n - 1)
            .and_then(|w| w.value.as_bytes().ok())
            .map(|b: &[u8]| b.to_vec())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// `valid_number`: an optional sign and digits, surrounded by whitespace
/// (the `isspace` set: space, tab, newline, vertical tab, form feed,
/// carriage return), wholly consuming the input. Overflow is invalid.
/// Skip leading whitespace without touching the byte it stops on.
fn skip_ws(data: &[u8]) -> &[u8] {
    let mut i = 0;
    while data.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    data.get(i..).unwrap_or(&[])
}

fn parse_number(data: &[u8]) -> Option<usize> {
    let mut rest = skip_ws(data);
    let mut negative = false;
    match rest.first() {
        Some(b'-') | Some(b'+') => {
            negative = rest.first() == Some(&b'-');
            rest = rest.get(1..).unwrap_or(&[]);
        }
        _ => {}
    }
    let mut value: i64 = 0;
    let mut any = false;
    let mut i = 0;
    while rest.get(i).is_some_and(u8::is_ascii_digit) {
        any = true;
        let digit = rest.get(i).copied().unwrap_or(b'0');
        value = value.checked_mul(10)?.checked_add((digit - b'0') as i64)?;
        i += 1;
    }
    rest = rest.get(i..).unwrap_or(&[]);
    if !rest.iter().all(|b| b.is_ascii_whitespace()) || !any || negative && value != 0 {
        return None;
    }
    usize::try_from(value).ok()
}

#[cfg(test)]
mod tests;
