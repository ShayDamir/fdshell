#![allow(clippy::unwrap_used)]

//! The operator gate's own rows (task #532): which operators the array module
//! owns, and which it hands back to `param_op.rs`'s ordinary arms. The answers
//! themselves are pinned in `tests/arrays.rs`.

use alloc::vec;
use alloc::vec::Vec;

use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::Join;
use crate::substitute::origin::Origin;
use crate::substitute::param_op::Anchor;
use crate::substitute::param_op::CaseKind;
use crate::substitute::param_op::ParamOp;
use crate::substitute::param_op::word::Word;
use crate::substitute::surface::{EscapeArm, PercentArm, TildeArm};

use super::apply;

fn bytes(text: &[u8]) -> ShortCStr {
    ShortCStr::from_vec(text.to_vec()).unwrap()
}

fn cell() -> ForkCell<ShellState> {
    let cell = ForkCell::new(ShellState::new());
    cell.borrow_mut()
        .unwrap()
        .set_str_array(&bytes(b"a"), vec![sys::ImportedStr::shell(bytes(b"1"))]);
    cell
}

/// A word with an empty body — the gate only reads `literal` for `:?`'s message.
fn word<'a>(cell: &'a ForkCell<ShellState>, literal: &'a ShortCStr) -> Word<'a> {
    Word {
        literal,
        mask: &[],
        start: 0,
        spans: &[],
        cell,
        join: Join::Args,
        force_unquoted: false,
        percent: PercentArm::Fires,
        tilde: TildeArm::Fires,
        escape: EscapeArm::Folds,
    }
}

/// The gate answers an array-shaped name for the operators it owns.
#[test]
fn the_owned_operators_are_the_arms_of_the_task() {
    let cell = cell();
    let blank: ShortCStr = ShortCStr::new();
    let w = word(&cell, &blank);
    for op in [
        ParamOp::Substring,
        ParamOp::Default(crate::substitute::param_op::Spelling::Colon),
        ParamOp::Alternate(crate::substitute::param_op::Spelling::Bare),
        ParamOp::Error(crate::substitute::param_op::Spelling::Colon),
        ParamOp::Assign(crate::substitute::param_op::Spelling::Colon),
        ParamOp::Assign(crate::substitute::param_op::Spelling::Bare),
    ] {
        let mut out = ShortCStr::new();
        assert!(
            apply(
                &bytes(b"a[@]"),
                op,
                &w,
                &cell,
                &mut out,
                &mut Origin::new(),
                true
            )
            .unwrap(),
            "{op:?} must be the array module's"
        );
    }
}

/// The pattern, case and substitution families are **not** the array module's:
/// the gate hands them back, and the ordinary arms answer them through the
/// parameter layer (the residual `tests/arrays.rs` pins).
#[test]
fn the_residual_families_go_back_to_the_ordinary_arms() {
    let cell = cell();
    let blank: ShortCStr = ShortCStr::new();
    let w = word(&cell, &blank);
    for op in [
        ParamOp::ShortestPrefix,
        ParamOp::LongestSuffix,
        ParamOp::Case(CaseKind::Upper(false)),
        ParamOp::Subst(false, None),
        ParamOp::Subst(false, Some(Anchor::Prefix)),
    ] {
        let mut out = ShortCStr::new();
        assert!(
            !apply(
                &bytes(b"a[@]"),
                op,
                &w,
                &cell,
                &mut out,
                &mut Origin::new(),
                true
            )
            .unwrap(),
            "{op:?} must stay on the ordinary arms"
        );
    }
}

/// An ordinary name is no shape at all, so the gate declines every operator.
#[test]
fn an_ordinary_name_is_no_shape() {
    let cell = cell();
    let blank: ShortCStr = ShortCStr::new();
    let w = word(&cell, &blank);
    let mut out = ShortCStr::new();
    assert!(
        !apply(
            &bytes(b"a"),
            ParamOp::Substring,
            &w,
            &cell,
            &mut out,
            &mut Origin::new(),
            true
        )
        .unwrap()
    );
}

/// `:=` with the word `q`, which returns whether the gate took the operator.
fn assign(cell: &ForkCell<ShellState>, content: &[u8]) -> bool {
    let literal = bytes(b"q");
    apply(
        &bytes(content),
        ParamOp::Assign(crate::substitute::param_op::Spelling::Colon),
        &word(cell, &literal),
        cell,
        &mut ShortCStr::new(),
        &mut Origin::new(),
        true,
    )
    .unwrap()
}

/// The elements `name` answers.
fn elements(cell: &ForkCell<ShellState>, name: &[u8]) -> Vec<ShortCStr> {
    cell.borrow().unwrap().elements_of(&bytes(name))
}

/// `:=` writes the shape's **slot** (`op/assign.rs`, task #532's verdict round):
/// the whole list for `[@]`, that one element for `[idx]`, and nothing at all
/// when a negative subscript has no slot. The expansion itself is pinned in
/// `tests/arrays.rs`.
#[test]
fn the_assign_arm_writes_the_shapes_slot() {
    let empty = ForkCell::new(ShellState::new());
    assert!(assign(&empty, b"a[@]"), "`[@]` is the gate's");
    assert_eq!(elements(&empty, b"a"), vec![bytes(b"q")]);
    let one = cell();
    assert!(assign(&one, b"a[2]"), "`[idx]` is the gate's");
    assert_eq!(
        elements(&one, b"a"),
        vec![bytes(b"1"), bytes(b"q")],
        "sparse, exactly as the store is"
    );
    let past = cell();
    assert!(assign(&past, b"a[-3]"), "`[-idx]` is the gate's");
    assert_eq!(elements(&past, b"a"), vec![bytes(b"1")]);
}

/// The write face refuses a parameter **name** with the scalar writer's own rule
/// (task #764): `?[@]` bails `?: cannot assign in this way` and leaves no element
/// behind — the store must not take a slot the scalar face can never write —
/// while the identifier control still writes its slot.
#[test]
fn the_assign_arm_refuses_a_parameter_name() {
    let cell = ForkCell::new(ShellState::new());
    let literal = bytes(b"q");
    let e = apply(
        &bytes(b"?[@]"),
        ParamOp::Assign(crate::substitute::param_op::Spelling::Colon),
        &word(&cell, &literal),
        &cell,
        &mut ShortCStr::new(),
        &mut Origin::new(),
        true,
    )
    .unwrap_err();
    assert!(matches!(
        e.current_context(),
        ResolveError::CannotAssign { var } if var.as_bytes().unwrap() == b"?"
    ));
    assert!(
        elements(&cell, b"?").is_empty(),
        "the bail must leave no write behind"
    );
    assert!(
        assign(&cell, b"a[@]"),
        "the identifier control still writes"
    );
    assert_eq!(elements(&cell, b"a"), vec![bytes(b"q")]);
}
