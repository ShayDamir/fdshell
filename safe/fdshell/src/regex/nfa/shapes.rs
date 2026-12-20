// mutants: -C --lib -- -E 'test(/^regex::/) | test(/^tests::bracket::/)'

//! The repetition and alternation shapes: the two retargeted jumps an
//! alternation needs, and the `*` / `?` tails a repetition's `min` copies are
//! followed by.

use error_stack::Report;

use super::super::ast::Node;
use super::build::{Cx, Inst, one};
use crate::error::cmd::CmdError;

/// `a|b|c` is `Split(<a>, <b|c>)`, `<a>`, `Jump(end)`, `<b|c>`: the split's
/// second target and the jump's target are only known once the rest is built,
/// so both are retargeted at the end. A **single** arm needs neither — its
/// `Split`'s second target would be the alternation's end, a path that skips the
/// arm's own code and seeds the visit-once rule with a bogus empty match.
pub(super) fn alt(cx: &mut Cx, arms: &[Node]) -> Result<(), Report<CmdError>> {
    let Some((first, rest)) = arms.split_first() else {
        return Ok(());
    };
    if rest.is_empty() {
        return one(cx, first);
    }
    let split = cx.insts.len();
    cx.push(Inst::Split(0, 0))?;
    one(cx, first)?;
    let jump = cx.insts.len();
    cx.push(Inst::Jump(0))?;
    let rest_start = cx.insts.len();
    retarget(cx, split, Inst::Split(split + 1, rest_start));
    alt(cx, rest)?;
    retarget(cx, jump, Inst::Jump(cx.insts.len()));
    Ok(())
}

/// A repetition: `min` copies, then the unbounded or the bounded tail.
pub(super) fn rep(
    cx: &mut Cx,
    node: &Node,
    min: u32,
    max: Option<u32>,
) -> Result<(), Report<CmdError>> {
    for _ in 0..min {
        one(cx, node)?;
    }
    match max {
        // `node*` and `node+` are the same shape: the `min` copies above already
        // emitted the leading iteration, so the star is the whole tail.
        None => star(cx, node),
        Some(max) => (min..max).try_for_each(|_| optional(cx, node)),
    }
}

/// `node*`: prefer another iteration, or leave.
fn star(cx: &mut Cx, node: &Node) -> Result<(), Report<CmdError>> {
    let split = cx.insts.len();
    cx.push(Inst::Split(0, 0))?;
    let body = cx.insts.len();
    one(cx, node)?;
    let jump = cx.insts.len();
    cx.push(Inst::Jump(0))?;
    retarget(cx, split, Inst::Split(body, cx.insts.len()));
    retarget(cx, jump, Inst::Jump(split));
    Ok(())
}

/// `node?`: take it, or skip it.
fn optional(cx: &mut Cx, node: &Node) -> Result<(), Report<CmdError>> {
    let split = cx.insts.len();
    cx.push(Inst::Split(0, 0))?;
    let body = cx.insts.len();
    one(cx, node)?;
    retarget(cx, split, Inst::Split(body, cx.insts.len()));
    Ok(())
}

/// Point the instruction at `at` at `inst` (a slice write, so no indexing).
fn retarget(cx: &mut Cx, at: usize, inst: Inst) {
    if let Some(slot) = cx.insts.get_mut(at) {
        *slot = inst;
    }
}
