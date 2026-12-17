//! The substitution family (`/`, `//`, XCU 2.6.2): replace the first — or, for
//! the doubled spelling, every — match of a glob pattern in the parameter's
//! value with a replacement. The body behind the operator is `pat/rep`, split
//! at the first separator [`scan::separator`] finds; a body with no separator
//! deletes the match. The match rule is **leftmost start, then the longest
//! match** ([`replace::substitute`]), the same matcher the `#`/`%` family uses
//! with the same `dotglob = true`, so `${v/*a/b}` replaces what `*a` matches.
//!
//! Both sides are **words**, and they are not the same word. The pattern side
//! takes the pattern family's surface policy — `~` and `%fd` off, escape pairs
//! kept — and goes through [`pattern::pattern_word`], so a trigger-free pattern
//! keeps its own mask slice (LESSONS: "The pattern's quote mask is the word's
//! mask slice"). The replacement side takes the value surface — every arm
//! fires, escapes fold — and goes through [`Word::expand`], so `${v/a/~}`
//! expands `$HOME` and `${v/a/\$HOME}` folds. Both are expanded **before** the
//! state is borrowed: a `$()` in either side forks a child, which cannot borrow
//! a state the parent holds (LESSONS: "Never hold a ForkCell borrow across a
//! recursive call that re-borrows").
//!
//! `&` in the **expanded** replacement is the matched text (bash's
//! `patsub_replacement`) — gated per byte on the replacement's output mask: a
//! `&` whose source byte was quoted or escaped is the literal `&`, and an
//! expansion's `&` inherits its trigger's bit (task #745). The replacement
//! side carries the **effective** mask ([`scan::effective`]) — the region-start
//! rule applied to the raw mask — so the enclosing `"${…}"` region reads
//! unquoted while an inner `'&'` region protects its bytes, and the escape
//! fold's `Quoted` bit survives into the output mask (LESSONS: "A pass that
//! reads an escape must run before the surface that folds it"). The name goes
//! through the shared nounset-checked lookup, so positionals and `!name` work
//! and `set -u` bails exactly as the pattern family's does; an unset name
//! pushes nothing at rc 0. Pinned in `tests/pattern_subst.rs` and
//! `subst/tests.rs`.
//!
//! The anchored spellings `${name/#pat/rep}` and `${name/%pat/rep}` (bash 5.2+,
//! task #746) carry an anchor behind the operator instead of a match rule: the
//! anchor joins the operator's width, and [`anchor`] replaces the match at the
//! value's start (`#`) or end (`%`), inserting on an empty pattern. `//` never
//! anchors, so the anchored walk never takes `global`.

// mutants: -C --lib -C --test -C pattern_subst -- -E 'test(/^substitute::/) | binary(pattern_subst)'

use error_stack::{Report, ResultExt};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;
use crate::substitute::origin::Origin;
use crate::substitute::surface::{EscapeArm, PercentArm, TildeArm};

use super::pattern;
use super::word::{Word, with_mask};
use anchor::Anchor;

pub(in crate::substitute) mod anchor;
mod replace;
mod scan;

/// Applies the substitution operator: `global` is the doubled spelling's
/// every-match rule, `at` bash's `#`/`%` anchor behind the operator (task #746,
/// which the doubled spelling never carries), `body_start` the word index of the
/// first braced-content byte. An unset name pushes nothing; `set -u` bails inside
/// `param_value`.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply(
    name: &ShortCStr,
    global: bool,
    at: Option<Anchor>,
    word: &Word,
    body_start: usize,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let body = word.literal;
    let sep = scan::separator(
        body.as_bytes().change_context(ResolveError::Never)?,
        word.mask,
        body_start,
        word.start,
    );
    let (pat, rep) = split(body, sep);
    let (pat_text, pat_mask) = pattern::pattern_word(&side(word, &pat, word.start, true))?;
    let rep_at = word.start + sep.map_or(body.len(), |i| i + 1);
    let rep_mask = scan::effective(word.mask, body_start);
    let rep = with_mask(side(word, &rep, rep_at, false), &rep_mask).expand()?;
    let state = borrow_state(cell)?;
    let Some(value) = state.param_value(name)? else {
        return Ok(());
    };
    let value = value.as_bytes().change_context(ResolveError::Never)?;
    let pat = pat_text.as_bytes().change_context(ResolveError::Never)?;
    let rep_text = rep.text.as_bytes().change_context(ResolveError::Never)?;
    let result = match at {
        Some(anchor) => anchor::apply(value, pat, &pat_mask, rep_text, &rep.mask, anchor)?,
        None => replace::substitute(value, pat, &pat_mask, rep_text, &rep.mask, global)?,
    };
    let before = out.len();
    out.push(&result);
    origin.append_boundaries(&rep.origin, before);
    Ok(())
}

/// The body's pattern and replacement texts. A body with no separator is all
/// pattern, so the replacement is empty and the match is deleted.
fn split(body: &ShortCStr, sep: Option<usize>) -> (ShortCStr, ShortCStr) {
    match sep {
        Some(i) => (
            body.get(..i).unwrap_or_default(),
            body.get(i + 1..).unwrap_or_default(),
        ),
        None => (body.clone(), ShortCStr::new()),
    }
}

/// One side of the body as a `Word` of its own: the outer word's mask, spans,
/// state and join travel with it, `start` moves to the side's first byte, and
/// the arm policy is the family's — the pattern side the pattern surface, the
/// replacement side the value surface. The caller swaps the replacement side's
/// mask for the effective one (task #745).
fn side<'a>(word: &Word<'a>, literal: &'a ShortCStr, start: usize, pattern: bool) -> Word<'a> {
    Word {
        literal,
        mask: word.mask,
        start,
        spans: word.spans,
        cell: word.cell,
        join: word.join,
        force_unquoted: false,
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
    }
}

#[cfg(test)]
mod tests;
