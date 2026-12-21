#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

//! The operand walk's own rows (task #800): the region claim, the two refusals
//! (R4 `+=`, R5 unclosed), the quoted `)` element (R6), the absolute-index mask
//! invariant the word pass carried, and `$_`'s word (R8).

use super::*;
use crate::mask::MaskBit;
use crate::parse::{BuiltinPrefix, CommandLine};
use alloc::vec;
use alloc::vec::Vec;
use sys::{Origin, Position, ShortCStr};

fn s(b: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(b.to_vec()).unwrap()
}

fn text(b: &[u8]) -> ScriptText {
    ScriptText::new(s(b), Position::new(1, 1), Origin::Shell)
}

/// One word of the list: its text, and whether every one of its bytes is quoted.
/// The tokenizer strips the quote bytes, so a "quoted" word here is the shape a
/// `")"` or a `"a b"` arrives as.
type Row = (&'static str, bool);

/// A `CommandLine` whose `args_mask`/`args_span`/`args_quoted` are parallel to
/// `args`, one bit per byte — the plumbing `parse.rs` produces.
fn cmdline(words: &[Row]) -> CommandLine {
    CommandLine {
        prefix: BuiltinPrefix::None,
        command: c"declare".into(),
        command_mask: vec![],
        command_span: vec![],
        command_quoted: false,
        env_assigns: vec![],
        args: words.iter().map(|(w, _)| s(w.as_bytes())).collect(),
        args_mask: words
            .iter()
            .map(|(w, quoted)| vec![MaskBit::from_quoted(*quoted); w.len()])
            .collect(),
        args_span: vec![vec![]; words.len()],
        args_quoted: words.iter().map(|(_, quoted)| *quoted).collect(),
        captures: vec![],
        redirects: vec![],
        pidvar: None,
        bg_force: false,
    }
}

/// The walk over `words`, from operand 0.
fn walk_of(words: &[Row]) -> Vec<Operand> {
    let cell = ForkCell::new(ShellState::new());
    walk(&cmdline(words), 0, &text(b"declare"), &cell).unwrap()
}

/// Every operand as `(name, the values it carries)` — a region's elements in
/// order, a scalar word's single value.
fn shape(operands: &[Operand]) -> Vec<(ShortCStr, Vec<ShortCStr>)> {
    operands
        .iter()
        .map(|operand| match operand {
            Operand::Word(name, value) => (
                name.clone(),
                value.iter().map(|v| v.value.clone()).collect(),
            ),
            Operand::Array { name, elements } => (
                name.clone(),
                elements.iter().map(|v| v.value.clone()).collect(),
            ),
        })
        .collect()
}

#[test]
fn a_glued_region_is_one_operand() {
    // bash: `declare -a m=(1 2); echo "${m[0]}"` → `1`. The three words the
    // tokenizer hands the surface are one operand, not three.
    assert_eq!(
        shape(&walk_of(&[("m=(1", false), ("2", false), (")", false)])),
        vec![(s(b"m"), vec![s(b"1"), s(b"2")])]
    );
}

#[test]
fn two_regions_of_one_call_are_two_operands() {
    // bash: `declare -a m=(1 2) n=(3 4)` → `${m[0]}${n[1]}` is `14`.
    assert_eq!(
        shape(&walk_of(&[
            ("m=(1", false),
            ("2", false),
            (")", false),
            ("n=(3", false),
            ("4", false),
            (")", false),
        ])),
        vec![
            (s(b"m"), vec![s(b"1"), s(b"2")]),
            (s(b"n"), vec![s(b"3"), s(b"4")]),
        ]
    );
}

#[test]
fn the_words_behind_a_closed_region_are_operands_again() {
    // bash reports `2` and `3` as identifiers and still assigns the array: the
    // claim stops at the closing `)` (R1).
    assert_eq!(
        shape(&walk_of(&[
            ("m=(1", false),
            ("2", false),
            (")", false),
            ("2", false),
            ("3", false),
        ])),
        vec![
            (s(b"m"), vec![s(b"1"), s(b"2")]),
            (s(b"2"), vec![]),
            (s(b"3"), vec![]),
        ]
    );
}

#[test]
fn an_empty_region_is_one_operand_with_no_elements() {
    // bash: `declare -a m=(); echo "${#m[@]}"` → `0`. The tokenizer keeps `m=(`
    // as the opener and emits the `)` as its own word, and the opener carried no
    // bytes and no quote material, so it contributes no element.
    assert_eq!(
        shape(&walk_of(&[("m=(", false), (")", false)])),
        vec![(s(b"m"), Vec::<ShortCStr>::new())]
    );
}

#[test]
fn an_append_name_never_claims() {
    // R4: `declare -a a+=(7)` keeps today's words until #776 lands the operator —
    // the predicate still answers the append flag, the claim does not take it.
    let operands = walk_of(&[("a+=(7", false), (")", false)]);
    assert!(
        !operands.iter().any(|o| matches!(o, Operand::Array { .. })),
        "a trailing-`+` name must not open a claim"
    );
}

#[test]
fn an_unclosed_region_is_not_claimed() {
    // R5: without a closing `)` word in the list the words stay ordinary
    // operands and today's reports stand.
    assert_eq!(
        shape(&walk_of(&[("m=(1", false), ("2", false)])),
        vec![(s(b"m"), vec![s(b"(1")]), (s(b"2"), vec![]),]
    );
}

#[test]
fn a_quoted_close_paren_is_an_element() {
    // R6, the mask gate: bash measures `declare -a m=(1 ")")` as two elements,
    // so the quoted `)` is word data and the unquoted one ends the region.
    assert_eq!(
        shape(&walk_of(&[("m=(1", false), (")", true), (")", false)])),
        vec![(s(b"m"), vec![s(b"1"), s(b")")])]
    );
}

#[test]
fn the_mask_comes_by_absolute_index_never_zip() {
    // The word pass's first invariant, kept by the walk: `from` moves the operand
    // list, never the mask row. A `zip` from 0 would read `-x…`'s quoted mask for
    // `m=(1` and refuse the claim.
    let cell = ForkCell::new(ShellState::new());
    let mut cmdline = cmdline(&[("xxxxxxxx", true), ("m=(1", false), (")", false)]);
    cmdline.args_mask[0] = vec![MaskBit::Quoted; 8];
    assert_eq!(
        shape(&walk(&cmdline, 1, &text(b"declare"), &cell).unwrap()),
        vec![(s(b"m"), vec![s(b"1")])]
    );
}

#[test]
fn a_scalar_word_keeps_its_two_halves() {
    // The word pass unchanged: the name on its own mask prefix, the value sliced
    // at the `=`.
    assert_eq!(
        shape(&walk_of(&[("x=1", false), ("bare", false)])),
        vec![
            (s(b"x"), vec![s(b"1")]),
            (s(b"bare"), Vec::<ShortCStr>::new())
        ]
    );
}

#[test]
fn a_region_contributes_its_name_to_the_consumed_word() {
    // R8: bash's `$_` is `m` after `declare -a m=(1 2)`, while a scalar word keeps
    // the `NAME=value` convention of #166/#632/#699.
    let operands = walk_of(&[("m=(1", false), ("2", false), (")", false)]);
    assert_eq!(consumed_word(operands.first().unwrap()), s(b"m"));
    let scalar = walk_of(&[("x=1", false)]);
    assert_eq!(consumed_word(scalar.first().unwrap()), s(b"x=1"));
}
