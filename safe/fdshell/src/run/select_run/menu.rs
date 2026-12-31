// mutants: --include-test fdshell --include-test loops

//! The `select` menu: bash's `print_select_list` byte-for-byte — the
//! column rule, the right-aligned indices and the tab/space indent to the
//! next entry's column, all written to stderr best-effort. The layout math
//! and the `COLUMNS`/`PS3` reads live in [`layout`].

mod layout;

use crate::state::ShellState;
use alloc::format;
use sys::ImportedStr;
use sys::fork_cell::ForkCell;

pub(super) use layout::{ps3, reply_is_empty};

/// Print the numbered menu for `words` to stderr (best-effort).
pub(super) fn print_menu(words: &[ImportedStr], cell: &ForkCell<ShellState>) {
    if words.is_empty() {
        let _ = sys::ERR.write_all(b"\n");
        return;
    }
    let max_word = words
        .iter()
        .map(|w| w.value.as_bytes().map_or(0, |b: &[u8]| b.len()))
        .max()
        .unwrap_or(0);
    let indices_len = layout::digits(words.len());
    let max_elem_len = max_word + indices_len + 2 + 2;
    let (rows, _cols) = layout::layout(words.len(), layout::columns(cell), max_elem_len);
    for row in 0..rows {
        print_row(words, row, rows, max_elem_len, indices_len);
    }
}

/// One menu row: column-major entries from `row`, each followed by an
/// indent to the next entry's column.
fn print_row(
    words: &[ImportedStr],
    row: usize,
    rows: usize,
    max_elem_len: usize,
    indices_len: usize,
) {
    let first_width = layout::digits(rows);
    let mut pos = 0usize;
    let mut ind = row;
    while let Some(word) = words.get(ind) {
        let width = if pos == 0 { first_width } else { indices_len };
        let ended = print_index(ind + 1, width, word);
        ind += rows;
        if ind >= words.len() {
            break;
        }
        print_indent(pos + ended, pos + max_elem_len);
        pos += max_elem_len;
    }
    let _ = sys::ERR.write_all(b"\n");
}

/// One entry: the index right-aligned to `width`, then `") "` and the word.
/// Returns the bytes consumed (word length plus the `") "` and the index
/// field) for the indent math.
fn print_index(number: usize, width: usize, word: &ImportedStr) -> usize {
    let number = format!("{:>width$}", number, width = width);
    let bytes = number.len() + 2 + word.value.as_bytes().map_or(0, |b: &[u8]| b.len());
    let _ = sys::ERR.write_all(number.as_bytes());
    let _ = sys::ERR.write_all(b") ");
    if let Ok(word_bytes) = word.value.as_bytes() {
        let _ = sys::ERR.write_all(word_bytes);
    }
    bytes
}

/// Advance `from` to `to` with tabs (8-column stops) then spaces, as bash's
/// `indent` does.
fn print_indent(from: usize, to: usize) {
    let mut from = from;
    while from < to {
        if from / 8 < to / 8 {
            let _ = sys::ERR.write_all(b"\t");
            from += 8 - from % 8;
        } else {
            let _ = sys::ERR.write_all(b" ");
            from += 1;
        }
    }
}

#[cfg(test)]
mod tests;
