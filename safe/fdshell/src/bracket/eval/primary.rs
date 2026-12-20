// mutants: -C --lib -- -E 'test(/^bracket::/) | test(/^tests::bracket::/)'

//! The **primary** dispatch of the `[[ … ]]` evaluator, split out of
//! `bracket/eval.rs` for the line budget the way `child/test/expr/parse.rs`
//! splits its own: the unary and binary registry rows, the pattern operators
//! they hand to `glob::match_component` with the pattern's own mask, and the
//! integer rows handed to [`intcmp`], which evaluates their operands
//! arithmetically where the registry parses strictly decimal.

use error_stack::{Report, ResultExt};
use hashbrown::HashMap;

use crate::bracket::lex::Item;
use crate::bracket::parse::PATTERN;
use crate::child::test::registry;
use crate::error::cmd::CmdError;
use crate::glob::match_component;
use crate::state::ShellState;
use sys::ExportedFd;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use super::expand::pattern as pattern_word;
use super::{intcmp, op_bytes, operand, regex};

pub(super) fn unary(
    items: &[Item],
    op: usize,
    arg: usize,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let op = op_bytes(items, op)?;
    let arg = operand(items, arg, cache, cell)?;
    let row = registry::lookup_unary(op).ok_or(Report::new(CmdError::Never))?;
    let state = cell.borrow().change_context(CmdError::Never)?;
    let ok = (row.mechanism)(op, arg.value.as_ref(), Some(&arg.origin), &state)
        .change_context(CmdError::Resolve)?;
    Ok(ok)
}

pub(super) fn binary(
    items: &[Item],
    lhs: usize,
    op: usize,
    rhs: usize,
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    let op = op_bytes(items, op)?;
    if PATTERN.contains(&op) {
        return pattern(items, lhs, rhs, op, cache, cell);
    }
    let (l, r) = (
        operand(items, lhs, cache, cell)?,
        operand(items, rhs, cache, cell)?,
    );
    // The six integer rows: bash evaluates their operands arithmetically on
    // this surface, the registry parses strictly decimal, so they never reach it.
    if intcmp::is_int_op(op) {
        return intcmp::compare(&l, op, &r, cell);
    }
    let row = registry::lookup_binary(op).ok_or(Report::new(CmdError::Never))?;
    let state = cell.borrow().change_context(CmdError::Never)?;
    let ok = (row.mechanism)(
        l.value.as_ref(),
        Some(&l.origin),
        op,
        r.value.as_ref(),
        Some(&r.origin),
        &state,
    )
    .change_context(CmdError::Resolve)?;
    Ok(ok)
}

/// `ARG == pattern` / `ARG != pattern`: the word side is a word, the pattern
/// side the `case` pattern surface, and the two are matched by the shared
/// matcher with the pattern's own mask (dotglob = true: a word pattern has no
/// FNM_PERIOD rule). `=~` is the ERE arm, which owns its own expansion and the
/// `BASH_REMATCH` write ([`regex`], task #756).
fn pattern(
    items: &[Item],
    lhs: usize,
    rhs: usize,
    op: &[u8],
    cache: &mut HashMap<ShortCStr, ExportedFd>,
    cell: &ForkCell<ShellState>,
) -> Result<bool, Report<CmdError>> {
    if op == b"=~" {
        return regex::regex(items, lhs, rhs, cache, cell);
    }
    let (pat, mask) = pattern_word(
        items.get(rhs).ok_or(Report::new(CmdError::Never))?,
        cache,
        cell,
    )
    .change_context(CmdError::Resolve)?;
    let word = operand(items, lhs, cache, cell)?;
    let hit = match_component(
        pat.as_bytes().change_context(CmdError::Never)?,
        &mask,
        word.value.as_ref().to_bytes(),
        true,
    );
    Ok(if op == b"!=" { !hit } else { hit })
}
