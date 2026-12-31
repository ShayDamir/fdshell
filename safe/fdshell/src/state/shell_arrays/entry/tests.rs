#![allow(clippy::unwrap_used)]
//! The one-element arms' tests (`state/shell_arrays/entry.rs`, task #532's
//! split): `name[idx]=value`, `unset name[idx]`, the element count and the index
//! list. The whole-list arms keep their tests in `shell_arrays/tests.rs`.
use alloc::vec;
use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;

use super::ShellState;
use crate::parse::array_ref::Subscript;

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn shell(b: &[u8]) -> ImportedStr {
    ImportedStr::shell(s(b))
}

/// Elements of `name` as the store + bridge rule answers them (bash, task #422).
fn elements(state: &ShellState, name: &[u8]) -> Vec<ShortCStr> {
    state.elements_of(&s(name))
}

fn set_scalar(state: &mut ShellState, name: &[u8], value: &[u8]) {
    state.set_var(s(name), shell(value));
}

#[test]
fn an_element_write_makes_the_name_an_array() {
    // bash: `a[1]=x; echo "${a[1]}|${a[@]}"` → `x|x`, so the store answers both.
    let mut state = ShellState::new();
    state.set_str_element(&s(b"a"), 1, shell(b"x"));
    assert_eq!(state.str_element(&s(b"a"), 1), Some(s(b"x")).as_ref());
    assert_eq!(elements(&state, b"a"), vec![s(b"x")]);
    assert!(state.holds_str_array(&s(b"a")));
}
#[test]
fn the_store_wins_index_zero_over_the_scalar() {
    // bash: `a=1; a[0]=x; echo "${a[@]}"` → `x` — the scalar is only the
    // fallback while the store holds no index 0.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"1");
    state.set_str_element(&s(b"a"), 0, shell(b"x"));
    assert_eq!(elements(&state, b"a"), vec![s(b"x")]);
    assert_eq!(state.var_value(&s(b"a")), Some(s(b"x")));
}
#[test]
fn a_plain_write_to_a_stored_name_writes_element_zero() {
    // bash: `a=(1 2); a=scalar; echo "${a[@]}"` → `scalar 2`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.set_str_element(&s(b"a"), 0, shell(b"scalar"));
    assert_eq!(elements(&state, b"a"), vec![s(b"scalar"), s(b"2")]);
    assert_eq!(state.var_value(&s(b"a")), Some(s(b"scalar")));
}
#[test]
fn str_element_reads_the_store_only() {
    // No bridge here: the caller decides the out-of-range reading (task #422).
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    assert_eq!(state.str_element(&s(b"a"), 0), None);
    state.set_str_element(&s(b"a"), 0, shell(b"x"));
    assert_eq!(state.str_element(&s(b"a"), 0), Some(s(b"x")).as_ref());
}
#[test]
fn an_element_write_materializes_the_scalar_at_index_zero() {
    // Rule 1 (task #532): bash `a=hello; a[1]=x` → `[hello x]`, so the first
    // element write copies the scalar into the store and retires it.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    state.set_str_element(&s(b"a"), 1, shell(b"x"));
    assert_eq!(elements(&state, b"a"), vec![s(b"hello"), s(b"x")]);
    assert_eq!(state.scalar_value(&s(b"a")), None);
    assert_eq!(state.var_value(&s(b"a")), Some(s(b"hello")));
}
#[test]
fn unset_one_element_leaves_the_array_in_place() {
    // bash: `a=(1 2); unset "a[1]"` → `[1] 1`, `unset "a[0]"` → `[2] 1`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.remove_str_element(&s(b"a"), Subscript::Pos(1));
    assert_eq!(elements(&state, b"a"), vec![s(b"1")]);
    assert!(state.holds_str_array(&s(b"a")));
    state.remove_str_element(&s(b"a"), Subscript::Pos(0));
    assert_eq!(elements(&state, b"a"), Vec::<ShortCStr>::new());
}
#[test]
fn a_negative_element_unset_counts_the_elements() {
    // bash: `a=(1 2); unset "a[-1]"` → `[1]`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.remove_str_element(&s(b"a"), Subscript::Neg(1));
    assert_eq!(elements(&state, b"a"), vec![s(b"1")]);
    // A subscript past the start removes nothing, and so does a name with no
    // store entry (there are no elements to count).
    state.remove_str_element(&s(b"a"), Subscript::Neg(9));
    state.remove_str_element(&s(b"b"), Subscript::Pos(0));
    assert_eq!(elements(&state, b"a"), vec![s(b"1")]);
}
#[test]
fn indices_of_mirrors_the_element_order() {
    // `a=(1); a[3]=x` → `${!a[@]}` = `0 3`; a scalar answers `0`; nothing answers
    // no index (task #532).
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1")]);
    state.set_str_element(&s(b"a"), 3, shell(b"x"));
    assert_eq!(state.indices_of(&s(b"a")), vec![0, 3]);
    set_scalar(&mut state, b"b", b"hello");
    assert_eq!(state.indices_of(&s(b"b")), vec![0]);
    assert!(state.indices_of(&s(b"c")).is_empty());
    // A scalar whose first element write landed elsewhere keeps the bridge's 0.
    set_scalar(&mut state, b"d", b"hello");
    state.set_str_element(&s(b"d"), 5, shell(b"x"));
    assert_eq!(state.indices_of(&s(b"d")), vec![0, 5]);
    assert_eq!(elements(&state, b"d"), vec![s(b"hello"), s(b"x")]);
    // The bridge's other home: an **inherited** scalar, which the element write
    // does not retire (it only takes `strings`), so index 0 is still the bridge.
    state.environ.push((s(b"e"), s(b"scalar")));
    state.set_str_element(&s(b"e"), 5, shell(b"x"));
    assert_eq!(state.indices_of(&s(b"e")), vec![0, 5]);
    assert_eq!(elements(&state, b"e"), vec![s(b"scalar"), s(b"x")]);
}
#[test]
fn the_element_count_is_the_store_only() {
    // The count a negative subscript runs against: a scalar has no store entry,
    // so it has no elements to count (bash `a: bad array subscript`).
    let mut state = ShellState::new();
    assert_eq!(state.str_element_count(&s(b"a")), None);
    set_scalar(&mut state, b"a", b"hello");
    assert_eq!(state.str_element_count(&s(b"a")), None);
    // The scalar materialized at 0 first, so the store now holds two.
    state.set_str_element(&s(b"a"), 4, shell(b"x"));
    assert_eq!(state.str_element_count(&s(b"a")), Some(2));
}

#[test]
fn unset_index_zero_of_a_scalar_takes_the_scalar_away() {
    // bash: `a=hello; unset "a[0]"` → `[] [] 0`, and the export attribute goes
    // with it — a scalar's index 0 *is* the scalar.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    state.exports.insert(s(b"a"), Some(shell(b"hello")));
    state.remove_str_element(&s(b"a"), Subscript::Pos(0));
    assert_eq!(state.scalar_value(&s(b"a")), None);
    assert!(!state.exports.contains_key(&s(b"a")));
    // Another index has nothing to remove.
    set_scalar(&mut state, b"b", b"hello");
    state.remove_str_element(&s(b"b"), Subscript::Pos(1));
    assert_eq!(state.scalar_value(&s(b"b")), Some(s(b"hello")).as_ref());
}

#[test]
fn a_negative_key_sorts_first_and_braced_negatives_skip_it() {
    // Task #872: arithmetic subscripts are signed keys. `a[-1]=99` stores
    // key -1, `elements_of` answers it first, and a braced `[-1]` still
    // counts only the non-negative keys.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"10"), shell(b"20")]);
    state.set_str_element(&s(b"a"), -1, shell(b"99"));
    assert_eq!(elements(&state, b"a"), vec![s(b"99"), s(b"10"), s(b"20")]);
    assert_eq!(state.indices_of(&s(b"a")), vec![-1, 0, 1]);
    assert_eq!(state.str_element_count(&s(b"a")), Some(2));
    assert_eq!(state.non_negative_key_from_end(&s(b"a"), 1), Some(1));
    assert_eq!(state.non_negative_key_from_end(&s(b"a"), 3), None);
    // Removing the braced last element takes key 1, leaving the negative key.
    state.remove_str_element(&s(b"a"), Subscript::Neg(1));
    assert_eq!(elements(&state, b"a"), vec![s(b"99"), s(b"10")]);
}

#[test]
fn a_negative_write_materializes_the_scalar_at_key_zero() {
    // The bridge sits at key 0, between the negative keys and the rest.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    state.set_str_element(&s(b"a"), -1, shell(b"99"));
    assert_eq!(elements(&state, b"a"), vec![s(b"99"), s(b"hello")]);
    assert_eq!(state.indices_of(&s(b"a")), vec![-1, 0]);
}
