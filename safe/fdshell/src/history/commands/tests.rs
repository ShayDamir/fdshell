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

/// `-s` drops the command's own entry and **leaves the boundary where it was**, clamped, so
/// an append after it carries the session's entries and never re-appends a startup one
/// (measured: bash appends from the startup boundary — `L1`,`L2` then `history -s foo` +
/// `history -a` appends the session's lines, not `L2` again).
#[test]
fn push_leaves_the_boundary_alone_so_the_append_set_is_the_sessions() {
    let (dir, _guard) = temp();
    let cell = seeded(&["L1", "L2", "history -s foo"], 2);
    push(&cell, &[word("foo")]);
    assert_eq!(
        cell.borrow().unwrap().history_read,
        2,
        "the boundary is untouched"
    );
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"L1".to_vec(), b"L2".to_vec(), b"foo".to_vec()],
        "the command's own entry is the one that leaves"
    );
    write_to(&cell, &word(&path(&dir, "t")), true).unwrap();
    assert_eq!(
        read(&dir, "t"),
        "foo\n",
        "the append carries the session's entry only"
    );
}

/// `-a` **advances** the boundary to the end of the list, so a repeat carries nothing new
/// (measured: three `-a` calls to one file leave bash's file with no duplicated line).
#[test]
fn append_advances_the_boundary_so_a_repeat_appends_nothing_twice() {
    let (dir, _guard) = temp();
    let cell = seeded(&["L1", "L2"], 1);
    let target = word(&path(&dir, "t"));
    write_to(&cell, &target, true).unwrap();
    write_to(&cell, &target, true).unwrap();
    write_to(&cell, &target, true).unwrap();
    assert_eq!(read(&dir, "t"), "L2\n");
    assert_eq!(cell.borrow().unwrap().history_read, 2);
}

/// `-w` over an **empty** list still touches the file: bash truncates or creates it at **0
/// bytes**, mode 0600 (measured), while `-a` with nothing to append creates nothing.
#[test]
fn write_over_an_empty_list_truncates_and_append_creates_nothing() {
    let (dir, _guard) = temp();
    let cell = seeded(&[], 0);
    let existing = path(&dir, "w");
    std::fs::write(&existing, b"OLD\n").unwrap();
    write_to(&cell, &word(&existing), false).unwrap();
    assert_eq!(
        read(&dir, "w"),
        "",
        "an empty list truncates what was there"
    );
    write_to(&cell, &word(&path(&dir, "new")), false).unwrap();
    assert_eq!(read(&dir, "new"), "");
    assert_eq!(
        mode_of(&path(&dir, "new")),
        0o600,
        "the mode bash gives a file it creates"
    );
    write_to(&cell, &word(&path(&dir, "a")), true).unwrap();
    assert!(
        !std::path::Path::new(&path(&dir, "a")).exists(),
        "-a with nothing to append creates nothing"
    );
}

/// `history -s` with **no operands** leaves the list alone: bash keeps its own `history -s`
/// entry and appends nothing (measured).
#[test]
fn push_without_operands_leaves_the_list_alone() {
    let cell = seeded(&["a", "b"], 2);
    push(&cell, &[]);
    assert_eq!(
        bytes_of(&snapshot(&cell)),
        vec![b"a".to_vec(), b"b".to_vec()]
    );
    assert_eq!(cell.borrow().unwrap().history_read, 2);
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

/// The mode of a file the shell created, as the measurement reads it.
fn mode_of(file: &str) -> u32 {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(file).unwrap().permissions().mode() & 0o777
}
