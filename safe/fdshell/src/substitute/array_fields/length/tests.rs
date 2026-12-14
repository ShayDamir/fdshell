#![allow(clippy::unwrap_used)]

//! The `${#…}` arm's own rows (task #532's split of `braced_arm.rs`), with the
//! `set -u` rule the arm owns: it demands a real array, and a real array answers
//! `0` for an out-of-range element where the expansion arm bails.

use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::state::ShellState;
use crate::substitute::array_fields::len;

fn bytes(text: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(text.to_vec()).unwrap()
}

fn shell(text: &[u8]) -> ImportedStr {
    ImportedStr::shell(bytes(text))
}

fn cell_with(name: &[u8], elements: &[&[u8]]) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_str_array(
        &bytes(name),
        elements.iter().map(|e| shell(e)).collect::<Vec<_>>(),
    );
    cell
}

fn bound_scalar(text: &[u8]) -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut().unwrap().set_var(bytes(b"a"), shell(text));
    cell
}

/// A cell with `set -u` on (bash's `-u`).
fn nounset(cell: ForkCell<ShellState>) -> ForkCell<ShellState> {
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    cell
}

#[test]
fn the_length_arm_answers_count_and_element_length() {
    // bash: `a=("b c" d); echo "${#a[0]} ${#a[1]} ${#a[@]}"` → `3 1 2`.
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    assert_eq!(len(&bytes(b"a[0]"), &cell).unwrap(), Some(3));
    assert_eq!(len(&bytes(b"a[1]"), &cell).unwrap(), Some(1));
    assert_eq!(len(&bytes(b"a[@]"), &cell).unwrap(), Some(2));
    assert_eq!(len(&bytes(b"a[*]"), &cell).unwrap(), Some(2));
    // The scalar bridge (bash: `a=hello; echo "${#a[@]} ${#a[0]}"` → `1 5`).
    let cell = bound_scalar(b"hello");
    assert_eq!(len(&bytes(b"a[@]"), &cell).unwrap(), Some(1));
    assert_eq!(len(&bytes(b"a[0]"), &cell).unwrap(), Some(5));
    // An unresolved element is `0` here (bash, `a=hello; echo "${#a[1]}"` →
    // `0`); only an ordinary name is the caller's reading.
    assert_eq!(len(&bytes(b"a[1]"), &cell).unwrap(), Some(0));
    assert_eq!(len(&bytes(b"a"), &cell).unwrap(), None);
}


/// The `set -u` rule (task #532, row J): the arm demands a **real array**, so a
/// mere scalar bails — the name for `[@]`/`[*]`, the whole subscript for `[idx]`
/// — while a real array answers `0` for an out-of-range element.
#[test]
fn the_arm_demands_a_real_array_under_nounset() {
    let cell = nounset(cell_with(b"a", &[b"1"]));
    assert_eq!(len(&bytes(b"a[5]"), &cell).unwrap(), Some(0));
    assert_eq!(len(&bytes(b"a[0]"), &cell).unwrap(), Some(1));
    assert_eq!(len(&bytes(b"a[@]"), &cell).unwrap(), Some(1));
    let cell = nounset(bound_scalar(b"hello"));
    assert!(len(&bytes(b"a[@]"), &cell).is_err());
    assert!(len(&bytes(b"a[0]"), &cell).is_err());
    assert!(len(&bytes(b"a[1]"), &cell).is_err());
    let cell = nounset(ForkCell::new(ShellState::new()));
    assert!(len(&bytes(b"q[@]"), &cell).is_err());
    // An ordinary name is still the caller's reading.
    assert_eq!(len(&bytes(b"a"), &cell).unwrap(), None);
}
