#![allow(clippy::unwrap_used)]

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::files::{read_from, write_to};
use super::{clear, delete, histfile_name, push};
use crate::history::{record, snapshot};
use crate::state::ShellState;
use testutil::{Scratch, scratch};

/// `history -c` clears the list **and resets the boundary**, so the next append carries only
/// what comes after the clear (measured with `histappend` on and a pre-existing file).
#[test]
fn clear_clears_the_list_and_resets_the_boundary() {
    let cell = seeded(&["a", "b"], 2);
    clear(&cell);
    assert!(snapshot(&cell).is_empty());
    assert_eq!(cell.borrow().unwrap().history_read, 0);
}

/// `-d` removes one entry, renumbers the rest and leaves the boundary alone, clamped to the
/// new length (measured both ways); a position past the end is `false`.
#[test]
fn delete_removes_one_entry_and_clamps_the_boundary() {
    let cell = seeded(&["a", "b", "c"], 2);
    assert!(delete(&cell, 1));
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"a".to_vec(), b"c".to_vec()]
    );
    assert_eq!(
        cell.borrow().unwrap().history_read,
        2,
        "the boundary is untouched"
    );
    assert!(!delete(&cell, 9), "an out-of-range position");
    assert_eq!(bytes_of(&snapshot(&cell)).len(), 2);
}

/// `-s` drops the command's own entry and appends the operands as **one** entry, joined with
/// a single space, through the record policy (measured).
#[test]
fn push_replaces_the_command_entry_with_the_joined_operands() {
    let cell = seeded(&["a"], 1);
    push(&cell, &[word("foo"), word("bar")]);
    assert_eq!(bytes_of(&snapshot(&cell)), vec![b"foo bar".to_vec()]);
    assert_eq!(cell.borrow().unwrap().history_read, 0);
}

/// …and the append goes through `HISTCONTROL` like every other entry (measured:
/// `HISTCONTROL=ignorespace` with a leading space recorded nothing).
#[test]
fn push_goes_through_the_control_policy() {
    let cell = seeded(&[], 0);
    assign(&cell, c"HISTCONTROL", c"ignorespace");
    push(&cell, &[word(" lead")]);
    assert!(snapshot(&cell).is_empty());
}

/// `-w` writes the whole list and `-a` writes the entries from the boundary on, both under
/// the file cap (measured: `-w` wrote every entry, `-a` appended the session's).
#[test]
fn write_to_writes_the_list_and_append_writes_the_session() {
    let (dir, _guard) = temp();
    let cell = seeded(&["a", "b"], 1);
    write_to(&cell, &word(&path(&dir, "w")), false).unwrap();
    assert_eq!(read(&dir, "w"), "a\nb\n");
    write_to(&cell, &word(&path(&dir, "a")), true).unwrap();
    assert_eq!(read(&dir, "a"), "b\n");
}

/// `-r` reads the whole file in as new entries and `-n` only the lines the file holds beyond
/// the ones the startup read already brought (measured: bash skips the file's first
/// `history_read` lines), and both append through the bound.
#[test]
fn read_from_reads_the_file_and_n_skips_the_read_lines() {
    let (dir, _guard) = temp();
    std::fs::write(path(&dir, "f"), b"a\nb\nc\n").unwrap();
    let cell = seeded(&["seed"], 1);
    read_from(&cell, &word(&path(&dir, "f")), false).unwrap();
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        bytes_of(&[word("seed"), word("a"), word("b"), word("c")])
    );
    let other = seeded(&["seed"], 1);
    read_from(&other, &word(&path(&dir, "f")), true).unwrap();
    assert_eq!(
        bytes_of(&snapshot(&other)),
        bytes_of(&[word("seed"), word("b"), word("c")])
    );
}

/// `HISTFILE`'s name as the flags name it, and the two answers an unset or empty name has
/// (measured: bash answers `HISTFILE: parameter null or not set` for both).
#[test]
fn histfile_name_reads_the_name_and_answers_none_for_an_empty_one() {
    let cell = seeded(&[], 0);
    assign(&cell, c"HISTFILE", c"/tmp/hist");
    assert_eq!(histfile_name(&cell), Some(word("/tmp/hist")));
    assign(&cell, c"HISTFILE", c"");
    assert_eq!(histfile_name(&cell), None, "an empty name is no path");
    assert_eq!(
        histfile_name(&seeded(&[], 0)),
        None,
        "an unset name is none too"
    );
}

/// A file that cannot be read is the command's failure (measured: rc 1), and an empty read
/// appends nothing.
#[test]
fn read_from_reports_a_missing_file() {
    let (dir, _guard) = temp();
    let cell = seeded(&[], 0);
    assert!(read_from(&cell, &word(&path(&dir, "none")), false).is_err());
    std::fs::write(path(&dir, "empty"), b"").unwrap();
    read_from(&cell, &word(&path(&dir, "empty")), false).unwrap();
    assert!(snapshot(&cell).is_empty());
}

fn seeded(lines: &[&str], read: usize) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().interactive = true;
    for line in lines {
        record(&cell, &input(line));
    }
    cell.borrow_mut().unwrap().history_read = read;
    cell
}

fn word(text: &str) -> ShortCStr {
    ShortCStr::from_vec(text.as_bytes().to_vec()).unwrap()
}

fn assign(
    cell: &ForkCell<ShellState>,
    name: &'static core::ffi::CStr,
    value: &'static core::ffi::CStr,
) {
    cell.borrow_mut().unwrap().set_var(
        ShortCStr::from(name),
        sys::ImportedStr::shell(ShortCStr::from(value)),
    );
}

fn input(text: &str) -> sys::ScriptText {
    sys::ScriptText::new(word(text), sys::Position::new(1, 1), sys::Origin::Stdin)
}

fn bytes_of(list: &[ShortCStr]) -> Vec<Vec<u8>> {
    list.iter()
        .map(|entry| entry.as_bytes().unwrap().to_vec())
        .collect()
}

fn temp() -> (String, Scratch) {
    let guard = scratch("history-commands");
    (guard.to_str().unwrap().to_string(), guard)
}

fn path(dir: &str, name: &str) -> String {
    format!("{dir}/{name}")
}

fn read(dir: &str, name: &str) -> String {
    std::fs::read_to_string(path(dir, name)).unwrap()
}
