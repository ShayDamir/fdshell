#![allow(clippy::unwrap_used)]
use alloc::vec;
use alloc::vec::Vec;

use sys::ImportedStr;
use sys::ShortCStr;

use crate::parse::array_ref::Subscript;
use crate::state::ShellState;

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
fn a_name_nothing_holds_has_no_elements() {
    let state = ShellState::new();
    assert_eq!(elements(&state, b"a"), Vec::<ShortCStr>::new());
    assert!(!state.holds_str_array(&s(b"a")));
}

#[test]
fn set_writes_sequential_indices() {
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    assert_eq!(elements(&state, b"a"), vec![s(b"1"), s(b"2")]);
    assert!(state.holds_str_array(&s(b"a")));
}

#[test]
fn an_empty_array_stays_empty() {
    // bash: `m=(); echo "${#m[@]}"` → `0`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"m"), Vec::new());
    assert_eq!(elements(&state, b"m"), Vec::<ShortCStr>::new());
    assert!(state.holds_str_array(&s(b"m")));
}

#[test]
fn the_scalar_is_index_zero() {
    // bash: `a=hello; echo "${a[0]}"` → `hello`, `${#a[@]}` → `1`.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    assert_eq!(elements(&state, b"a"), vec![s(b"hello")]);
}

#[test]
fn an_append_to_a_scalar_lands_after_the_bridge() {
    // bash: `a=hello; a+=(x); echo "${a[@]}"` → `hello x`.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    state.append_str_array(&s(b"a"), vec![shell(b"x")]);
    assert_eq!(elements(&state, b"a"), vec![s(b"hello"), s(b"x")]);
}

#[test]
fn an_append_starts_at_the_next_index() {
    // bash: `m=(1); m+=(3); echo "${m[@]}"` → `1 3`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"m"), vec![shell(b"1")]);
    state.append_str_array(&s(b"m"), vec![shell(b"3")]);
    assert_eq!(elements(&state, b"m"), vec![s(b"1"), s(b"3")]);
}

#[test]
fn a_sparse_store_keeps_bash_order() {
    // bash: `a=(); a[5]=x` answers `${a[@]}` = `x`, `${#a[@]}` = `1`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), Vec::new());
    state.set_str_element(&s(b"a"), 5, shell(b"x"));
    assert_eq!(elements(&state, b"a"), vec![s(b"x")]);
}

#[test]
fn the_environ_scalar_is_the_bridge_too() {
    // bash: `export FOO=bar; echo "${FOO[@]}"` → `bar`.
    let mut state = ShellState::new();
    state.environ.push((s(b"FOO"), s(b"bar")));
    assert_eq!(elements(&state, b"FOO"), vec![s(b"bar")]);
}

#[test]
fn unset_takes_the_store_entry() {
    // bash: `a=(1 2); unset a; echo "${#a[@]}"` → `0`.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.unset_var(&s(b"a"));
    assert!(!state.holds_str_array(&s(b"a")));
    assert_eq!(elements(&state, b"a"), Vec::<ShortCStr>::new());
}

#[test]
fn a_name_only_in_the_store_is_a_variable_to_unset() {
    // `unset`'s no-option rule reads `is_variable` first, and the array store is
    // one of the stores `unset_var` owns — so `a=(1 2); unset a` (bash: `${#a[@]}`
    // = `0`) must not fall through to the function store.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.unset_name(&s(b"a"));
    assert!(!state.holds_str_array(&s(b"a")));
    assert_eq!(elements(&state, b"a"), Vec::<ShortCStr>::new());
}

#[test]
fn a_plain_name_reads_element_zero() {
    // bash: `a=(1 2); echo "$a"` → `1`; an append to a name that holds nothing
    // starts at index 0, so the store answers the plain name too.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    assert_eq!(state.var_value(&s(b"a")), Some(s(b"1")));
    state.append_str_array(&s(b"b"), vec![shell(b"x")]);
    assert_eq!(state.var_value(&s(b"b")), Some(s(b"x")));
}

#[test]
fn a_stored_name_without_index_zero_falls_back_to_the_scalar() {
    // bash: `a=hello; a+=(x); echo "$a"` → `hello` — the bridge's index 0 is
    // the scalar, so the plain-name lookup answers it too.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"hello");
    state.append_str_array(&s(b"a"), vec![shell(b"x")]);
    assert_eq!(state.var_value(&s(b"a")), Some(s(b"hello")));
}

#[test]
fn an_empty_array_retires_the_shell_scalar() {
    // bash: `a=5; a=()` → `[] [] [0]` (task #792): the empty store is a real
    // store, not a bridge over a surviving scalar.
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"5");
    state.set_str_array(&s(b"a"), Vec::new());
    assert_eq!(elements(&state, b"a"), Vec::<ShortCStr>::new());
    assert_eq!(state.var_value(&s(b"a")), None);
    assert_eq!(state.scalar_value(&s(b"a")), None);
    assert!(state.holds_str_array(&s(b"a")));
}

#[test]
fn an_empty_array_retires_the_environ_scalar() {
    // bash: inherited `FOO=bar; FOO=()` → `declare -ax FOO=()`, no child row.
    let mut state = ShellState::new();
    state.environ.push((s(b"FOO"), s(b"bar")));
    state.set_str_array(&s(b"FOO"), Vec::new());
    assert_eq!(elements(&state, b"FOO"), Vec::<ShortCStr>::new());
    assert_eq!(state.var_value(&s(b"FOO")), None);
    assert!(!state.environ.iter().any(|(k, _)| k.eq_bytes(b"FOO")));
    assert!(state.holds_str_array(&s(b"FOO")));
}

#[test]
fn a_non_empty_array_also_retires_the_scalar() {
    // bash: `a=5; a=(1 2); unset "a[0]"` → `[] [2] 1` — taking index 0 must
    // not resurrect the scalar the whole-list write retired (task #792).
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"5");
    state.set_str_array(&s(b"a"), vec![shell(b"1"), shell(b"2")]);
    state.remove_str_element(&s(b"a"), Subscript::Pos(0));
    assert_eq!(elements(&state, b"a"), vec![s(b"2")]);
    assert_eq!(state.var_value(&s(b"a")), None);
}

#[test]
fn an_array_write_demotes_an_export_row_to_attribute_only() {
    // bash ships no child row for an exported array; the row keeps `-x`
    // (task #792, task #768's attribute-only shape).
    let mut state = ShellState::new();
    state.exports.insert(s(b"a"), Some(shell(b"5")));
    state.set_str_array(&s(b"a"), vec![shell(b"1")]);
    assert_eq!(state.exports.get(&s(b"a")), Some(&None));
    state.set_str_array(&s(b"a"), Vec::new());
    assert_eq!(state.exports.get(&s(b"a")), Some(&None));
}

#[test]
fn a_readonly_array_write_leaves_the_scalar_and_store_untouched() {
    // The guards run before the retirement, so a refused write retires
    // nothing (task #792).
    let mut state = ShellState::new();
    set_scalar(&mut state, b"a", b"5");
    state.set_str_array(&s(b"a"), vec![shell(b"1")]);
    state.readonly.insert(s(b"a"), ());
    assert!(!state.set_str_array(&s(b"a"), Vec::new()));
    assert_eq!(elements(&state, b"a"), vec![s(b"1")]);
    // A scalar-only readonly name keeps its scalar too.
    set_scalar(&mut state, b"b", b"5");
    state.readonly.insert(s(b"b"), ());
    assert!(!state.set_str_array(&s(b"b"), Vec::new()));
    assert_eq!(state.var_value(&s(b"b")), Some(s(b"5")));
}

#[test]
fn an_append_after_a_negative_only_store_starts_at_zero() {
    // Task #872: `next_str_index` is signed, so a store whose highest key
    // is -1 appends at 0, not at 1.
    let mut state = ShellState::new();
    state.set_str_element(&s(b"a"), -1, shell(b"99"));
    state.append_str_array(&s(b"a"), vec![shell(b"x")]);
    assert_eq!(elements(&state, b"a"), vec![s(b"99"), s(b"x")]);
    assert_eq!(state.indices_of(&s(b"a")), vec![-1, 0]);
}

#[test]
fn a_negative_key_joins_the_element_order_first() {
    // Task #872: signed keys sort ascending, so a negative element leads
    // the list even when it was written after the positive ones.
    let mut state = ShellState::new();
    state.set_str_array(&s(b"a"), vec![shell(b"10"), shell(b"20")]);
    state.set_str_element(&s(b"a"), -1, shell(b"99"));
    assert_eq!(elements(&state, b"a"), vec![s(b"99"), s(b"10"), s(b"20")]);
}
