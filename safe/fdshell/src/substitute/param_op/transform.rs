//! The transform family (`@Q` `@K` `@k` `@E` `@a` `@A`, bash 5.3): `@` plus one
//! table byte opens the operator and the value is rewritten in place — quoted
//! for reuse, escapes expanded, or answered as an attribute form. The case
//! aliases (`@U`/`@u`/`@L`, measured equal to `^^`/`^`/`,,`) take the case
//! family's own arms, so no new transform logic serves them. Bytes outside the
//! table keep their name reading, which is what makes bash's `bad substitution`
//! rows zero-code divergences (task #718). Pinned in `tests/transform.rs` and
//! `transform/tests.rs`.

// mutants: -C --lib -C --test -C transform -- -E 'test(/^substitute::/) | binary(transform)'

use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;

use super::{CaseKind, ParamOp};

pub(super) mod attrs;
pub(super) mod escape;
pub(super) mod quote;

/// One transform operator's identity, measured on bash 5.3.20: `@Q` `@K` `@k`
/// quote the value for reuse (`@K`/`@k` are `@Q`'s aliases on scalars — their
/// array enumeration is a subscript-shape divergence), `@E` expands the value's
/// escapes, `@a` reports the attribute flags, `@A` answers the assignment form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::substitute) enum TransformKind {
    /// `@Q` `@K` `@k` — the value quoted for reuse.
    Quote,
    /// `@E` — backslash escapes expanded.
    Escape,
    /// `@a` — the attribute flag string.
    AttrFlags,
    /// `@A` — the assignment form.
    AssignForm,
}

/// The operator at `op` + `next`: the table is the family's whole scan rule —
/// one table byte after `@` opens it, any other byte (including nothing) keeps
/// its name reading. `U`/`u`/`L` answer the case family's arms (measured equal
/// to `^^`/`^`/`,,`, including on non-letters), so they borrow `Case`; the
/// scan gives the whole family its two-byte width regardless of the arm.
pub(super) fn op_at(op: u8, next: Option<u8>) -> Option<ParamOp> {
    if op != b'@' {
        return None;
    }
    match next {
        Some(b'U') => Some(ParamOp::Case(CaseKind::Upper(true))),
        Some(b'u') => Some(ParamOp::Case(CaseKind::Upper(false))),
        Some(b'L') => Some(ParamOp::Case(CaseKind::Lower(true))),
        Some(b'Q') | Some(b'K') | Some(b'k') => Some(ParamOp::Transform(TransformKind::Quote)),
        Some(b'E') => Some(ParamOp::Transform(TransformKind::Escape)),
        Some(b'a') => Some(ParamOp::Transform(TransformKind::AttrFlags)),
        Some(b'A') => Some(ParamOp::Transform(TransformKind::AssignForm)),
        _ => None,
    }
}

/// Applies the transform arm: the value through the nounset-checked lookup,
/// rewritten per the kind and pushed whole. An unset name pushes nothing;
/// `set -u` bails inside the lookup (the case arm's shape). The attribute rows
/// read the stores themselves — they answer attributes, not values, and their
/// boundness is the store test, not the lookup's.
pub(super) fn apply(
    name: &ShortCStr,
    kind: TransformKind,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    let state = borrow_state(cell)?;
    match kind {
        TransformKind::Quote => quote::push(&state, name, out),
        TransformKind::Escape => escape::push(&state, name, out),
        TransformKind::AttrFlags => attrs::push(&state, name, false, out),
        TransformKind::AssignForm => attrs::push(&state, name, true, out),
    }
}

#[cfg(test)]
mod tests;
