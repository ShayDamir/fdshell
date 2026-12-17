//! The match walk and the `&` splice of `${name/pat/rep}`. The walk starts at
//! every byte of the value and takes the **longest** `k > 0` the glob matcher
//! accepts there — bash's "the longest match of PATTERN in the expanded value
//! is replaced" — so `${v/a*/X}` on `abc` replaces `abc`, not `a`. The matcher
//! is `glob::match_component` with the same `dotglob = true` the `#`/`%` family
//! passes, so a word pattern has no `FNM_PERIOD` rule here either; the walk is
//! iterative, never recursive (LESSONS: "Recursive glob_match caused stack
//! overflow on long inputs").
//!
//! On a hit the replacement is emitted with every **unquoted** `&` byte
//! replaced by the matched text, and the walk resumes **after** the match in
//! the original — `${v//aa/b}` on `aaa` is `ba`, not `bb` — so a replacement is
//! never re-scanned. The single spelling stops after the first hit and emits
//! the tail. `k > 0` is load-bearing twice over: an empty pattern matches
//! nothing (`${v//}` leaves the value whole), and it is what keeps the walk
//! advancing. The anchored family (`anchor.rs`) is the exception that inserts on
//! an empty pattern; it reuses `match_len` and `splice` here.
//!
//! The `&`'s own bit of the replacement's output mask decides
//! (task #745): the escape fold protects the folded byte and a quoted source
//! byte stays quoted, so `\&` and `'&'` are literal; an expansion's `&`
//! inherits its trigger's bit.

// mutants: -C --lib -C --test -C pattern_subst -- -E 'test(/^substitute::/) | binary(pattern_subst)'
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ShortCStr;

use crate::error::resolve::ResolveError;
use crate::glob::match_component;
use crate::mask::MaskBit;
use crate::mask::quoted_at;

/// The substituted value: every match of `pat` in `value` replaced by `rep`,
/// every match for `global`, the first only otherwise.
pub(super) fn substitute(
    value: &[u8],
    pat: &[u8],
    pat_mask: &[MaskBit],
    rep: &[u8],
    rep_mask: &[MaskBit],
    global: bool,
) -> Result<ShortCStr, Report<ResolveError>> {
    let mut out: Vec<u8> = Vec::with_capacity(value.len());
    let mut start = 0usize;
    while start < value.len() {
        let Some(k) = match_len(pat, pat_mask, value, start) else {
            out.push(*value.get(start).ok_or(ResolveError::Never)?);
            start += 1;
            continue;
        };
        let matched = value.get(start..start + k).ok_or(ResolveError::Never)?;
        splice(&mut out, rep, rep_mask, matched);
        start += k;
        if !global {
            break;
        }
    }
    out.extend_from_slice(value.get(start..).ok_or(ResolveError::Never)?);
    ShortCStr::from_vec(out).change_context(ResolveError::Never)
}

/// The longest `k > 0` for which `value[start..start + k]` matches `pat` in
/// full, `None` when no length does. Candidates run descending, so the first
/// hit is the longest; the range starts at 1, which is what makes an empty
/// pattern match nothing and the walk terminate.
pub(super) fn match_len(
    pat: &[u8],
    pat_mask: &[MaskBit],
    value: &[u8],
    start: usize,
) -> Option<usize> {
    let n = value.len().saturating_sub(start);
    (1..=n).rev().find(|&k| {
        value
            .get(start..start + k)
            .is_some_and(|c| match_component(pat, pat_mask, c, true))
    })
}

/// The replacement with every unquoted `&` byte replaced by the matched text.
/// The output mask is parallel to the text by construction, so the bit's index
/// is the byte's own: a quoted bit (an escape fold or a quoted source byte)
/// emits the literal `&`, an unquoted one the matched text; `quoted_at` pads
/// past the end unquoted, the defensive read the rule relies on. The anchored
/// family's walk shares it (`anchor.rs`), which splices the **empty** match for
/// its insertion rule.
pub(super) fn splice(out: &mut Vec<u8>, rep: &[u8], rep_mask: &[MaskBit], matched: &[u8]) {
    for (i, &b) in rep.iter().enumerate() {
        if b == b'&' && !quoted_at(rep_mask, i) {
            out.extend_from_slice(matched);
        } else {
            out.push(b);
        }
    }
}

#[cfg(test)]
mod tests;
