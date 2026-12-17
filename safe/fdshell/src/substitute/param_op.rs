// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -C --test -C pattern -C --test -C pattern_subst -C --test -C transform -- -E 'test(/^substitute::/) | binary(pattern) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes) | binary(pattern_subst) | binary(transform)'

use error_stack::Report;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::state::ShellState;
use crate::substitute::array_fields;
use crate::substitute::origin::Origin;
use crate::substitute::surface::{EscapeArm, PercentArm, TildeArm};

mod op;
mod policy;
mod scan;
pub(in crate::substitute) mod word;

pub(in crate::substitute) use op::{CaseKind, ParamOp, Spelling};
use policy::{join_of, pattern_family};
pub(super) use scan::split_operator;
pub(in crate::substitute) use subst::anchor::Anchor;
use word::Word;

pub(super) mod case;
pub(super) mod colon;
pub(super) mod pattern;
pub(super) mod subst;
pub(super) mod substring;
pub(super) mod transform;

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
    quoted: bool,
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
    // The array arms (task #532): a braced content with a subscript is not a
    // name the parameter layer can answer, so the shape's own module takes the
    // operators it owns and every other one falls through unchanged.
    if array_fields::op::apply(name, op, &w, cell, out, origin, quoted)? {
        return Ok(());
    }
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
        ParamOp::Transform(kind) => transform::apply(name, kind, cell, out),
        ParamOp::Subst(double, anchor) => {
            subst::apply(name, double, anchor, &w, content_start, cell, out, origin)
        }
        ParamOp::Substring => substring::apply(name, source, cell, out),
    }
}
