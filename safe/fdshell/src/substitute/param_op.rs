// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -C --test -C pattern -C --test -C pattern_subst -- -E 'test(/^substitute::/) | binary(pattern) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes) | binary(pattern_subst)'

use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::Join;
use crate::substitute::origin::Origin;
use crate::substitute::surface::{EscapeArm, PercentArm, TildeArm};

mod op;
mod scan;
mod word;

pub(in crate::substitute) use op::{CaseKind, ParamOp, Spelling};
pub(super) use scan::split_operator;
use word::Word;

pub(super) mod case;
pub(super) mod colon;
pub(super) mod pattern;
pub(super) mod subst;
pub(super) mod substring;

/// The join the operator word's `$@`/`$*` uses, per the rows measured in bash
/// 5.3.9: `:=` stores the scalar it measured, so it joins into one text; `:?`
/// reports a message, which always space-joins; `:-` and `:+` produce a value
/// for the word surface, so they keep [`Join::Args`]. Keyed on the arm identity,
/// so both spellings of an arm join the same way. The pattern family's positional
/// words reach the join through the same arm (task #174 — `set -- a b; v='a b';
/// "${v#$@}"` strips, `IFS=,` puts a comma into the `${v#$*}` pattern).
fn join_of(op: ParamOp) -> Join {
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
/// same policy.
fn pattern_family(op: ParamOp) -> bool {
    matches!(
        op,
        ParamOp::ShortestPrefix
            | ParamOp::LongestPrefix
            | ParamOp::ShortestSuffix
            | ParamOp::LongestSuffix
            | ParamOp::Case(_)
    )
}

/// Applies the operator, appending the expansion to `out`. `mask` is the word's
/// quote mask, `spans` its zero-byte quote spans and `content_start` the word
/// index of the first braced-content byte, so each arm can slice all three under
/// its own bytes. The word-carrying arms — both spellings of each — hand their
/// word to `word.rs`, which runs it through the ordinary word pipeline first
/// (task #561); the pattern arm runs the same pipeline with its own surface
/// policy (task #174) and matches with the **output** mask. `origin` is the
/// outer word's provenance, which replays a quoted `$@`'s boundaries.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_param_op(
    name: &ShortCStr,
    op: ParamOp,
    source: &ShortCStr,
    mask: &[MaskBit],
    content_start: usize,
    spans: &[usize],
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let pattern = pattern_family(op);
    let w = Word {
        literal: source,
        mask,
        start: content_start + name.len() + op.word_offset(),
        spans,
        cell,
        join: join_of(op),
        force_unquoted: matches!(op, ParamOp::Error(_)),
        percent: if pattern {
            PercentArm::Off
        } else {
            PercentArm::Fires
        },
        tilde: if pattern {
            TildeArm::Off
        } else {
            TildeArm::Fires
        },
        escape: if pattern {
            EscapeArm::Keeps
        } else {
            EscapeArm::Folds
        },
    };
    match op {
        ParamOp::Default(_) | ParamOp::Alternate(_) | ParamOp::Error(_) => {
            colon::apply(name, op, &w, cell, out, origin)
        }
        ParamOp::Assign(_) => colon::assign(name, op, &w, cell, out, origin),
        ParamOp::ShortestPrefix
        | ParamOp::LongestPrefix
        | ParamOp::ShortestSuffix
        | ParamOp::LongestSuffix => pattern::apply(name, op, &w, cell, out),
        ParamOp::Case(kind) => case::apply(name, kind, &w, cell, out),
        ParamOp::Subst(double) => subst::apply(name, double, &w, content_start, cell, out, origin),
        ParamOp::Substring => substring::apply(name, source, cell, out),
    }
}
