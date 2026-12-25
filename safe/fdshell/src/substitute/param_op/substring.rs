//! The substring arm (POSIX XCU 2.6.2, task #175): the lone `:` — a colon
//! followed by a byte outside the four arm bytes (`param_op/scan.rs`) — is the
//! marker, and everything behind the marker byte is `offset[:length]`, each side
//! an arithmetic expression run by `crate::arith` (so `$()`, `$(( ))`, `${}` and
//! variable references fire inside it — bash's model — and a non-integer value
//! answers 0, as fdshell's arith already answers it). The **first** `:` of the
//! body is the offset/length separator, which is why `var="${var::-1}"` trims
//! the last byte: the empty operand text is 0 — the empty side *is* the zero
//! rule, not an `arith` expression — an empty body answers `0` there too
//! (task #785), but the pre-expansion guard keeps an unexpanded empty
//! operand from running the expansion pass at all.
//! A negative offset counts from the end and a negative length trims the end; a
//! computed end before the start is bash's `substring expression < 0` (rc 1),
//! while a start off either end of the value is the empty result at rc 0.
//! Bytes, not characters; the other kept divergences are README's. There is no
//! word pipeline on the operands: bash's arithmetic takes the bytes verbatim (a
//! quote byte is a syntax error there), so the arm folds nothing, splits
//! nothing, and fires no `~`/`%fd` arm. Pinned in `tests/substring.rs` and
//! `substring/tests.rs`.

// mutants: --include-test fdshell --include-test substring

use core::ops::Range;
use error_stack::{Report, ResultExt, ensure};
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::arith;
use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use crate::substitute::borrow_state;

/// The body's `offset[:length]` split at the first `:`. `Some` is a **present**
/// length (whose text may be empty → 0); `None` is no length at all → the whole
/// tail from the start.
pub(in crate::substitute) fn split_body(body: &ShortCStr) -> (ShortCStr, Option<ShortCStr>) {
    match body.split_once_byte(b':') {
        Some((offset, length)) => (offset, Some(length)),
        None => (body.clone(), None),
    }
}

/// One operand as its value: an arithmetic expression through `crate::arith` —
/// which splices `$()`, `$(( ))` and `${}` and resolves variable references —
/// or `0` when its text is empty, which is the zero rule, not an expression.
pub(in crate::substitute) fn operand(
    text: &ShortCStr,
    cell: &ForkCell<ShellState>,
) -> Result<i64, Report<ResolveError>> {
    if text.is_empty() {
        return Ok(0);
    }
    arith::eval(text.as_bytes().change_context(ResolveError::Never)?, cell)
}

/// The byte range the slice takes. `start` counts from the end when the offset
/// is negative; the end is the value's end with no length, the clamped
/// `start + length` with a non-negative one, and `len + length` with a negative
/// one — and a negative length whose end lands before `start` is bash's
/// `substring expression < 0`. `Ok(None)` is the empty result at rc 0: a start
/// off either end of the value. The guards make the `i64`-to-`usize` casts
/// lossless.
pub(in crate::substitute) fn byte_range(
    len: i64,
    offset: i64,
    length: Option<i64>,
) -> Result<Option<Range<usize>>, Report<ResolveError>> {
    let start = if offset < 0 { len + offset } else { offset };
    if start < 0 || start >= len {
        return Ok(None);
    }
    let end = match length {
        None => len,
        Some(n) if n < 0 => {
            let end = len + n;
            ensure!(end >= start, ResolveError::SubstringNegative);
            end
        }
        Some(n) => len.min(start.saturating_add(n)),
    };
    Ok(Some(start as usize..end as usize))
}

/// Applies the substring operator: `body` is everything behind the marker byte.
/// The operands run **before** the state is borrowed — arithmetic splices `$()`,
/// which forks, and no borrow may be held across it (LESSONS: "Never hold a
/// ForkCell borrow across a recursive call that re-borrows") — and bash runs the
/// body's substitutions before the name lookup: `set -u` +
/// `${undef:$(echo >&2 SIDE)}` prints `SIDE`, then bails on the name. The name
/// goes through the shared, nounset-checked lookup the pattern family uses
/// (positionals and `!name` included); an unset name with `set -u` off pushes
/// nothing.
pub(super) fn apply(
    name: &ShortCStr,
    body: &ShortCStr,
    cell: &ForkCell<ShellState>,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    let (offset_text, length_text) = split_body(body);
    let offset = operand(&offset_text, cell)?;
    let length = match &length_text {
        Some(text) => Some(operand(text, cell)?),
        None => None,
    };
    let state = borrow_state(cell)?;
    let Some(value) = state.param_value(name)? else {
        return Ok(());
    };
    let len = i64::try_from(value.len()).change_context(ResolveError::Never)?;
    if let Some(range) = byte_range(len, offset, length)? {
        let part = value.get(range).ok_or(ResolveError::Never)?;
        out.push(&part);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
