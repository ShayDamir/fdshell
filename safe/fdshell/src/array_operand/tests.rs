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
            Operand::Word(name, value, _) => (
                name.clone(),
                value.iter().map(|v| v.value.clone()).collect(),
            ),
            Operand::Array { name, elements } => (
                name.clone(),
                elements.iter().map(|v| v.value.clone()).collect(),
            ),
            Operand::Fd(name, ..) => (name.clone(), Vec::new()),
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
    // R4: `declare -a a+=(7)` keeps today's words — #776 lands the scalar
    // `+=` operator only, the region-append claim still does not take it.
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

/// One word operand as `(name, value, append)` — the shape the surfaces judge.
fn word(operand: &Operand) -> (ShortCStr, Option<ShortCStr>, bool) {
    match operand {
        Operand::Word(name, value, append) => (
            name.clone(),
            value.as_ref().map(|v| v.value.clone()),
            *append,
        ),
        Operand::Array { .. } | Operand::Fd(..) => panic!("expected a word operand"),
    }
}

/// Task #776: the `+=` append flag rides the operand — stripped on the
/// expanded name, only with an `=` and a non-empty base.
#[test]
fn an_append_word_strips_one_plus_and_flags_it() {
    assert_eq!(
        word(walk_of(&[("a+=x", false)]).first().unwrap()),
        (s(b"a"), Some(s(b"x")), true)
    );
    assert_eq!(
        word(walk_of(&[("a+=", false)]).first().unwrap()),
        (s(b"a"), Some(s(b"")), true),
        "an empty value is still the append form"
    );
    assert_eq!(
        word(walk_of(&[("a++=x", false)]).first().unwrap()),
        (s(b"a+"), Some(s(b"x")), true),
        "one `+` is the operator, the base keeps the other"
    );
    // The `$_` word and the diagnostic keep the `+`.
    let operands = walk_of(&[("a+=x", false)]);
    assert_eq!(consumed_word(operands.first().unwrap()), s(b"a+=x"));
}

#[test]
fn a_bare_plus_and_an_empty_base_keep_the_plus() {
    assert_eq!(
        word(walk_of(&[("a+", false)]).first().unwrap()),
        (s(b"a+"), None, false)
    );
    assert_eq!(
        word(walk_of(&[("+=x", false)]).first().unwrap()),
        (s(b"+"), Some(s(b"x")), false)
    );
}

#[test]
fn a_quoted_open_paren_is_not_a_region_opener() {
    // Only the `(` byte is quoted: the region-open gate must read the mask
    // at `name.len() + 1` (the `(`), not at a neighbour byte.
    let cell = ForkCell::new(ShellState::new());
    let mut cmdline = cmdline(&[("a+=(9", false)]);
    cmdline.args_mask[0] = vec![
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Unquoted,
        MaskBit::Quoted,
        MaskBit::Unquoted,
    ];
    let operands = walk(&cmdline, 0, &text(b"declare"), &cell).unwrap();
    assert_eq!(
        word(operands.first().unwrap()),
        (s(b"a"), Some(s(b"(9")), true)
    );
}

#[test]
fn a_region_opener_keeps_the_plus_for_the_identifier_rule() {
    // R4 stays: `a+=(7` is not claimed, and the scalar path must not turn
    // it into an append of `(7` — the name keeps its `+`.
    assert_eq!(
        word(walk_of(&[("a+=(7", false)]).first().unwrap()),
        (s(b"a+"), Some(s(b"(7")), false)
    );
    // A quoted `(` is value data, not a region opener (the `opens` mask gate).
    assert_eq!(
        word(walk_of(&[("a+=(9", true)]).first().unwrap()),
        (s(b"a"), Some(s(b"(9")), true)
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
