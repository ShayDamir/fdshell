// mutants: --include-test fdshell --include-test arith --include-test set_opts
//! Pre-expansion of `$(…)`, nested `$((…))`, `${…}` and the unbraced
//! positional/special parameters (`$1`, `$*`, `$?`, `$#`, `$-`) inside a
//! `$((…))` body.
//!
//! The raw body bytes are walked once and each substitution is spliced in
//! place with its result, so the remainder is a single arithmetic expression
//! the lex/parse/eval pipeline can consume (bash's model: expand first, then
//! evaluate the resulting string). A `${…}` region is handed to the word path's
//! non-split substitution entry, which owns param-ops, positionals and nesting
//! inside the region; the unbraced specials take the same entry through
//! [`expand_special`].

use alloc::vec::Vec;
use error_stack::{Report, ResultExt, bail, ensure};
use sys::fork_cell::ForkCell;

use crate::arith::expand_brace::splice_brace;
use crate::arith::expand_special::splice_special;
use crate::error::resolve::ResolveError;
use crate::paren_scan::scan_at;
use crate::state::ShellState;

/// Expand `$(…)` command substitutions, nested `$((…))`, `${…}` parameter
/// expansions and the unbraced positional/special parameters in a `$((…))`
/// body, splicing each result in place. The remaining `$` forms (`$$`, `$!`,
/// `$name`, `$)`, `$ x`, a trailing `$`) are copied verbatim and reach the
/// lexer, which owns the two Toks and the syntax error. `fold` says
/// whether a nested `$((…))` re-enters the folding `eval` (raw-text entry)
/// or the no-fold entry (`let`).
pub(super) fn expand_body(
    body: &[u8],
    cell: &ForkCell<ShellState>,
    fold: bool,
) -> Result<Vec<u8>, Report<ResolveError>> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&c) = body.get(i) {
        i += 1;
        if c == b'$' && body.get(i) == Some(&b'(') {
            i = splice_dollar_paren(body, i, cell, fold, &mut out)?;
            continue;
        }
        if c == b'$' && body.get(i) == Some(&b'{') {
            i = splice_brace(body, i - 1, cell, &mut out)?;
            continue;
        }
        if c == b'$'
            && let Some(j) = splice_special(body, i - 1, cell, &mut out)?
        {
            i = j;
            continue;
        }
        out.push(c);
    }
    Ok(out)
}

/// Splice the `$(…)` or `$((…))` whose opening `(` is at `body[open]` into
/// `out`, returning the index just past the construct.
fn splice_dollar_paren(
    body: &[u8],
    open: usize,
    cell: &ForkCell<ShellState>,
    fold: bool,
    out: &mut Vec<u8>,
) -> Result<usize, Report<ResolveError>> {
    if body.get(open + 1) == Some(&b'(') {
        return splice_arith(body, open + 2, cell, fold, out);
    }
    let Some((inner, close)) = scan_at(body, open + 1, 1) else {
        bail!(ResolveError::UnclosedParen);
    };
    let captured =
        crate::cmd_subst::run_and_capture(&inner, cell).change_context(ResolveError::ArithSubst)?;
    // The producer's bytes are an ingestion point too, so a NUL answers the frame the
    // word path names for them (`substitute/mask.rs::push_captured`); the lexer has no
    // NUL arm, so the byte would otherwise surface as a bare syntax error.
    if captured.contains(&0) {
        bail!(ResolveError::SubstNul);
    }
    out.extend_from_slice(&captured);
    Ok(close)
}

/// Splice a nested `$((…))` whose inner body starts at `start`, consuming both
/// closers. The result is the nested expression's decimal value.
fn splice_arith(
    body: &[u8],
    start: usize,
    cell: &ForkCell<ShellState>,
    fold: bool,
    out: &mut Vec<u8>,
) -> Result<usize, Report<ResolveError>> {
    let Some((inner, close)) = scan_at(body, start, 2) else {
        bail!(ResolveError::UnclosedParen);
    };
    // The scan's `)` is the inner closer; the outer closer must follow it,
    // else the `$((` is not fully closed.
    ensure!(body.get(close) == Some(&b')'), ResolveError::UnclosedParen);
    let value = crate::nest::deeper(cell, ResolveError::ArithTooDeep, || {
        if fold {
            super::eval(&inner, cell)
        } else {
            super::eval_no_fold(&inner, cell)
        }
    })?;
    // `render` writes decimal digits only, so neither step can fail.
    let Ok(text) = super::render(value) else {
        bail!(ResolveError::Never);
    };
    let Ok(bytes) = text.as_bytes() else {
        bail!(ResolveError::Never);
    };
    out.extend_from_slice(bytes);
    Ok(close + 1)
}
