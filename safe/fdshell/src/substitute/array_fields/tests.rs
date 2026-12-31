#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use alloc::vec;
use alloc::vec::Vec;

use hashbrown::HashMap;

use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::mask::MaskBit::{Quoted, Unquoted};
use crate::parse::array_ref::Subscript;
use crate::state::ShellState;
use crate::substitute::origin::Origin;

use sys::siginfo::WaitStatus;

use super::braced_arm::adjacent;
use super::{Shape, element_value, fields, join, len, shape, whole_word};

/// A word with one mask bit per byte, the shape the fast path claims.
fn word(text: &[u8], bit: MaskBit) -> (ShortCStr, Vec<MaskBit>) {
    (bytes(text), vec![bit; text.len()])
}

fn bytes(text: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(text.to_vec()).unwrap()
}

fn shell(text: &[u8]) -> ImportedStr {
    ImportedStr::shell(bytes(text))
}

/// A state whose `a` holds `elements` (bash: `a=(…)`).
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

/// A state whose last pipeline is bash's `true | false` — the statuses `(0 1)`,
/// recorded through the funnel (`state/setters.rs`, task #652).
fn pipeline_of_two() -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut()
        .unwrap()
        .record_pipeline_statuses(vec![WaitStatus::Exited(0), WaitStatus::Exited(1)]);
    cell
}

/// The field texts one word expands to — the shape the caller globs.
fn fields_of(
    word: &ShortCStr,
    mask: &[MaskBit],
    quoted: bool,
    cell: &ForkCell<ShellState>,
) -> Vec<ShortCStr> {
    let mut cache = HashMap::new();
    crate::substitute::word_fields(
        word,
        mask,
        &[],
        quoted,
        crate::substitute::PercentArm::Fires,
        &mut cache,
        cell,
    )
    .unwrap()
    .into_iter()
    .map(|(field, _)| field)
    .collect()
}

#[test]
fn the_whole_word_shape_claims_only_the_list_reads() {
    let (w, mask) = word(b"${a[@]}", Unquoted);
    assert_eq!(whole_word(&w, &mask), Some((bytes(b"a"), false)));
    let (w, mask) = word(b"${a[*]}", Quoted);
    assert_eq!(whole_word(&w, &mask), Some((bytes(b"a"), true)));
    // A single element and a plain name are not the fast path's shape.
    let (w, mask) = word(b"${a[1]}", Unquoted);
    assert_eq!(whole_word(&w, &mask), None);
    let (w, mask) = word(b"${a}", Unquoted);
    assert_eq!(whole_word(&w, &mask), None);
    // The region guard (the `$@` guard's analogue): a word whose last byte sits
    // outside the trigger byte's quote region is the general path's.
    let (w, mut mask) = word(b"${a[@]}x", Quoted);
    mask[7] = Unquoted;
    assert_eq!(whole_word(&w, &mask), None);
    // One substitution only: the first `}` closes the brace, and a `#`/`!`
    // content is the length or the indirect arm.
    assert_eq!(whole_word(&bytes(b"${a[@]}-${b[@]}"), &[]), None);
    assert_eq!(whole_word(&bytes(b"${#a[@]}"), &[]), None);
    assert_eq!(whole_word(&bytes(b"${!a[@]}"), &[]), None);
    assert_eq!(
        whole_word(&bytes(b"${a[*]}"), &[]),
        Some((bytes(b"a"), true))
    );
    assert_eq!(
        whole_word(&bytes(b"${a[@]}"), &[]),
        Some((bytes(b"a"), false))
    );
}

#[test]
fn a_quoted_whole_word_at_is_one_field_per_element() {
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    let (w, mask) = word(b"${a[@]}", Quoted);
    assert_eq!(
        fields_of(&w, &mask, true, &cell),
        vec![bytes(b"b c"), bytes(b"d")]
    );
}

#[test]
fn a_quoted_whole_word_star_is_one_joined_field() {
    // `[*]` joins with the first `IFS` byte, `[@]` keeps the elements apart —
    // the positional pair's rule, and the two spellings agree.
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    let (w, mask) = word(b"${a[*]}", Quoted);
    assert_eq!(fields_of(&w, &mask, true, &cell), vec![bytes(b"b c d")]);
}

#[test]
fn an_ifs_of_nothing_concatenates_the_join() {
    // bash: `IFS=; a=("b c" d); printf "[%s]" "${a[*]}"` → `[b cd]`.
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    cell.borrow_mut().unwrap().ifs = ShortCStr::new();
    let (w, mask) = word(b"${a[*]}", Quoted);
    assert_eq!(fields_of(&w, &mask, true, &cell), vec![bytes(b"b cd")]);
}

#[test]
fn an_unquoted_whole_word_splits_each_element_separately() {
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    let (w, mask) = word(b"${a[@]}", Unquoted);
    assert_eq!(
        fields_of(&w, &mask, false, &cell),
        vec![bytes(b"b"), bytes(b"c"), bytes(b"d")]
    );
}

#[test]
fn the_empty_array_keeps_the_positional_contract() {
    // A fully quoted `[@]` *is* the element list, so an empty array is no field
    // at all (task #219); a fully quoted `[*]` is its single joined word, empty.
    let cell = cell_with(b"a", &[]);
    let (w, mask) = word(b"${a[@]}", Quoted);
    assert!(fields_of(&w, &mask, true, &cell).is_empty());
    let (w, mask) = word(b"${a[*]}", Quoted);
    assert_eq!(fields_of(&w, &mask, true, &cell), vec![ShortCStr::new()]);
    // Unquoted, an empty array is no field either, and a partly quoted word that
    // carried quotes keeps the one empty field (the `push_quoted_empty` rule).
    let (w, mask) = word(b"${a[@]}", Unquoted);
    assert!(fields_of(&w, &mask, false, &cell).is_empty());
    assert!(
        fields(&bytes(b"a"), false, false, false, &cell)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        fields(&bytes(b"a"), false, false, true, &cell)
            .unwrap()
            .len(),
        1
    );
}

/// The embedded arm and the whole-word path, pinned side by side (LESSONS
/// "`$@` has two join rules"): the boundary model for a quoted `[@]`, the IFS
/// join for `[*]`.
#[test]
fn the_embedded_arm_splits_at_the_element_boundaries() {
    // bash: `printf "[%s]" "x ${a[@]} y"` → `[x b c][d y]`.
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    let (w, mask) = word(b"x ${a[@]} y", Quoted);
    assert_eq!(
        fields_of(&w, &mask, true, &cell),
        vec![bytes(b"x b c"), bytes(b"d y")]
    );
}

#[test]
fn the_embedded_star_join_stays_one_field() {
    // bash: `printf "[%s]" "x ${a[*]} y"` → `[x b c d y]`.
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    let (w, mask) = word(b"x ${a[*]} y", Quoted);
    assert_eq!(fields_of(&w, &mask, true, &cell), vec![bytes(b"x b c d y")]);
}

#[test]
fn the_embedded_element_read_walks_the_one_namespace_rule() {
    // The store's element, and the scalar answering index 0.
    let cell = cell_with(b"a", &[b"b c", b"d"]);
    let (w, mask) = word(b"${a[1]}", Unquoted);
    assert_eq!(fields_of(&w, &mask, false, &cell), vec![bytes(b"d")]);
    let cell = bound_scalar(b"hello");
    let (w, mask) = word(b"${a[0]}|${a[1]}", Unquoted);
    assert_eq!(fields_of(&w, &mask, false, &cell), vec![bytes(b"hello|")]);
}

#[test]
fn the_shape_reads_every_array_spelling() {
    assert!(matches!(
        shape(&bytes(b"a[@]")),
        Some(Shape::All { name, star: false }) if name == bytes(b"a")
    ));
    assert!(matches!(
        shape(&bytes(b"a[*]")),
        Some(Shape::All { star: true, .. })
    ));
    assert!(matches!(
        shape(&bytes(b"a[12]")),
        Some(Shape::Element {
            subscript: Subscript::Pos(12),
            ..
        })
    ));
    // `array_ref::split_index_ref` owns the `[digits]` read; a non-numeric tail
    // and an empty name are no array shape.
    assert_eq!(shape(&bytes(b"a[x]")), None);
    assert_eq!(shape(&bytes(b"[@]")), None);
}

#[test]
fn the_join_and_adjacent_helpers_agree_with_their_positional_twins() {
    // `[*]`: joined by the first `IFS` byte, concatenated when there is none;
    // a quoted `[@]`: adjacent, with a boundary between (the boundaries are what
    // the field tests above cut on).
    let parts = vec![bytes(b"x"), bytes(b"y")];
    assert_eq!(join(&parts, Some(b',')).unwrap(), bytes(b"x,y"));
    assert_eq!(join(&parts, None).unwrap(), bytes(b"xy"));
    let mut out = ShortCStr::new();
    adjacent(&parts, &mut out, &mut Origin::new());
    assert_eq!(out, bytes(b"xy"));
}

#[test]
fn nounset_bails_on_an_unresolved_element_only() {
    // bash: `set -u; a=(1); echo "${a[3]}"` → `a[3]: unbound variable`, while an
    // unset name's `[@]` expands empty at rc 0.
    let cell = cell_with(b"a", &[b"1"]);
    cell.borrow_mut().unwrap().options |= crate::options::NOUNSET;
    let (w, mask) = word(b"${a[3]}", Unquoted);
    let mut cache = HashMap::new();
    let e = crate::substitute::word_fields(
        &w,
        &mask,
        &[],
        false,
        crate::substitute::PercentArm::Fires,
        &mut cache,
        &cell,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::UnboundVariable { var } if var.as_bytes().unwrap() == b"a[3]"
    ));
    let (w, mask) = word(b"${q[@]}", Unquoted);
    assert!(
        crate::substitute::word_fields(
            &w,
            &mask,
            &[],
            false,
            crate::substitute::PercentArm::Fires,
            &mut cache,
            &cell
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn the_special_name_reads_through_the_same_arms() {
    // bash: `true | false`, then `"${PIPESTATUS[@]}"` → one word per element,
    // `"${PIPESTATUS[*]}"` → the two join rules (LESSONS), `"${PIPESTATUS[1]}"` →
    // `1`, and `${#PIPESTATUS[@]}` → `2`. The words themselves are pinned in
    // `tests/pipestatus.rs`; here the arms are (task #652).
    let cell = pipeline_of_two();
    let (w, mask) = word(b"${PIPESTATUS[@]}", Quoted);
    assert_eq!(
        fields_of(&w, &mask, true, &cell),
        vec![bytes(b"0"), bytes(b"1")]
    );
    let (w, mask) = word(b"${PIPESTATUS[*]}", Quoted);
    assert_eq!(fields_of(&w, &mask, true, &cell), vec![bytes(b"0 1")]);
    let (w, mask) = word(b"${PIPESTATUS[1]}", Unquoted);
    assert_eq!(fields_of(&w, &mask, false, &cell), vec![bytes(b"1")]);
    assert_eq!(len(&bytes(b"PIPESTATUS[@]"), &cell).unwrap(), Some(2));
    assert_eq!(len(&bytes(b"PIPESTATUS[1]"), &cell).unwrap(), Some(1));
}

#[test]
fn the_special_name_element_answer_stays_in_range() {
    // The store answers the name, so an in-range index answers and an
    // out-of-range one stays `None` — the caller's nounset reading, which bash
    // measures as `PIPESTATUS[9]: unbound variable`.
    let cell = pipeline_of_two();
    let state = cell.borrow().unwrap();
    let name = bytes(b"PIPESTATUS");
    assert_eq!(
        element_value(&name, Subscript::Pos(0), &state),
        Some(bytes(b"0"))
    );
    assert_eq!(
        element_value(&name, Subscript::Pos(1), &state),
        Some(bytes(b"1"))
    );
    assert_eq!(element_value(&name, Subscript::Pos(9), &state), None);
    // A regular name keeps the store's own rule: its sparse element answers, and
    // the scalar bridge answers index 0 of a plain variable (bash, task #422).
    let regular = bytes(b"a");
    let cell = cell_with(b"a", &[b"one", b"two"]);
    let state = cell.borrow().unwrap();
    assert_eq!(
        element_value(&regular, Subscript::Pos(1), &state),
        Some(bytes(b"two"))
    );
    let cell = bound_scalar(b"hello");
    let state = cell.borrow().unwrap();
    assert_eq!(
        element_value(&regular, Subscript::Pos(0), &state),
        Some(bytes(b"hello"))
    );
}

#[test]
fn a_negative_subscript_counts_the_elements() {
    // bash: `a=(b c); echo "${a[-1]}"` → `c`, `${a[-2]}` → `b`, `${#a[-1]}` →
    // `1` (task #532). A negative that runs past the start stays unresolved.
    let cell = cell_with(b"a", &[b"b", b"c"]);
    let state = cell.borrow().unwrap();
    let name = bytes(b"a");
    assert_eq!(
        element_value(&name, Subscript::Neg(1), &state),
        Some(bytes(b"c"))
    );
    assert_eq!(
        element_value(&name, Subscript::Neg(2), &state),
        Some(bytes(b"b"))
    );
    assert_eq!(element_value(&name, Subscript::Neg(3), &state), None);
    // The sparse store counts elements, not the highest index: bash
    // `a=(1); a[3]=x` answers `${a[-1]}` = `x`.
    let cell = cell_with(b"a", &[b"1"]);
    let state = cell.borrow().unwrap();
    assert_eq!(element_value(&name, Subscript::Pos(3), &state), None);
    let cell = cell_with(b"a", &[b"1"]);
    let mut state = cell.borrow_mut().unwrap();
    state.set_str_element(&name, 3, ImportedStr::shell(bytes(b"x")));
    assert_eq!(
        element_value(&name, Subscript::Neg(1), &state),
        Some(bytes(b"x"))
    );
}

#[test]
fn a_negative_subscript_on_a_mere_scalar_is_unresolved() {
    // bash: `a=hello; echo "${a[-1]}"` answers nothing at rc 0 with
    // `a: bad array subscript` — a scalar has no elements to count (task #532).
    let cell = bound_scalar(b"hello");
    let state = cell.borrow().unwrap();
    let name = bytes(b"a");
    assert_eq!(element_value(&name, Subscript::Neg(1), &state), None);
    // A positive one keeps the bridge's index 0.
    assert_eq!(
        element_value(&name, Subscript::Pos(0), &state),
        Some(bytes(b"hello"))
    );
}

#[test]
fn a_braced_negative_skips_negative_keys() {
    // Task #872: a negative key written by an arithmetic subscript is not
    // counted by a braced negative, which counts only non-negative keys.
    let cell = cell_with(b"a", &[b"10", b"20"]);
    let mut state = cell.borrow_mut().unwrap();
    let name = bytes(b"a");
    state.set_str_element(&name, -1, ImportedStr::shell(bytes(b"99")));
    assert_eq!(
        element_value(&name, Subscript::Neg(1), &state),
        Some(bytes(b"20"))
    );
    assert_eq!(
        element_value(&name, Subscript::Neg(2), &state),
        Some(bytes(b"10"))
    );
    assert_eq!(element_value(&name, Subscript::Neg(3), &state), None);
}

#[test]
fn the_scalar_bridge_counts_as_key_zero_for_braced_negatives() {
    // Task #872: `non_negative_keys` includes the scalar bridge at key 0
    // when the store holds no 0, so an append to a scalar counts it.
    let cell = bound_scalar(b"hello");
    cell.borrow_mut()
        .unwrap()
        .append_str_array(&bytes(b"a"), vec![shell(b"x")]);
    let state = cell.borrow().unwrap();
    assert_eq!(state.non_negative_keys(&bytes(b"a")), Some(vec![0, 1]));
    assert_eq!(state.str_element_count(&bytes(b"a")), Some(2));
    assert_eq!(
        element_value(&bytes(b"a"), Subscript::Neg(2), &state),
        Some(bytes(b"hello"))
    );
}

#[test]
fn a_pipestatus_negative_reads_the_rendered_list() {
    // The PIPESTATUS arm counts the rendered list, not a store.
    let cell = pipeline_of_two();
    let state = cell.borrow().unwrap();
    let name = bytes(b"PIPESTATUS");
    assert_eq!(
        element_value(&name, Subscript::Neg(1), &state),
        Some(bytes(b"1"))
    );
    assert_eq!(
        element_value(&name, Subscript::Neg(2), &state),
        Some(bytes(b"0"))
    );
    assert_eq!(element_value(&name, Subscript::Neg(3), &state), None);
}
