// mutants: -C --lib -C --test -C colon -C --test -C pattern -C --test -C transform -- -E 'test(/^substitute::/) | binary(colon) | binary(pattern) | binary(transform)'
//! The two per-arm policies `apply_param_op` reads, split out for the line
//! budget (task #532): which [`Join`] an operator word uses, and whether the arm
//! belongs to the **pattern family** — which is what decides the three surface
//! policies of `surface.rs`. Both are pure data on the operator, so neither arm
//! has to know the other.

use super::ParamOp;
use crate::substitute::Join;

/// The join the operator word's `$@`/`$*` uses, per the rows measured in bash
/// 5.3.9: `:=` stores the scalar it measured, so it joins into one text; `:?`
/// reports a message, which always space-joins; `:-` and `:+` produce a value
/// for the word surface, so they keep [`Join::Args`]. Keyed on the arm identity,
/// so both spellings of an arm join the same way. The pattern family's positional
/// words reach the join through the same arm (task #174 — `set -- a b; v='a b';
/// "${v#$@}"` strips, `IFS=,` puts a comma into the `${v#$*}` pattern).
pub(super) fn join_of(op: ParamOp) -> Join {
    match op {
        ParamOp::Assign(_) => Join::Assign,
        ParamOp::Error(_) => Join::Message,
        _ => Join::Args,
    }
}

/// The word-carrying arms' arm policies (`surface.rs`): the colon family
/// entered with every arm live (task #561); the pattern family expands only
/// the `$`-arms — a leading `~` stays literal (`HOME=/h; v=/h_zz; ${v#~*}`
/// keeps the value), no `%fd` expands (`v=xy; x=1; ${v#%x}` keeps it), and the
/// `\` arm keeps its pairs because the pattern grammar consumes them at the
/// match (measured 2026-12-07 against bash 5.3.20, pinned in `tests/pattern.rs`).
/// The case family's pattern argument is a pattern word too, so it takes the
/// same policy, and the transform family has no word at all — the same
/// wordless classification (task #718).
pub(super) fn pattern_family(op: ParamOp) -> bool {
    matches!(
        op,
        ParamOp::ShortestPrefix
            | ParamOp::LongestPrefix
            | ParamOp::ShortestSuffix
            | ParamOp::LongestSuffix
            | ParamOp::Case(_)
            | ParamOp::Transform(_)
    )
}
