// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

//! The two positional emit helpers of `at_star.rs` (task #222 split, to keep
//! [`super`] under the 90-LoC cap): the adjacent push with a quoted word
//! boundary per positional, and the `sep`-joined single-span push. Both surfaces
//! share them, so the join rules cannot drift between the arms (LESSONS: "`$@`
//! has two join rules").

use error_stack::Report;
use sys::{ImportedStr, ShortCStr};

use crate::error::resolve::ResolveError;
use crate::substitute::{origin::Origin, positional::join};

/// Push every positional adjacent to the text built so far, recording a
/// quoted word boundary at the start of each one after the first: the word
/// list is the **caller's** to cut — the splitting path splits it, the pattern
/// path cuts on the boundaries and keeps the first piece.
pub(super) fn adjacent<'a>(
    positional: impl IntoIterator<Item = &'a ImportedStr>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) {
    for (j, p) in positional.into_iter().enumerate() {
        if j > 0 {
            origin.boundary(out.len(), true);
        }
        let before = out.len();
        out.push(p);
        origin.record(before, out.len());
    }
}

/// Push the positionals joined by `sep` (`None` concatenates) as one
/// expansion span.
pub(super) fn joined<'a>(
    positional: impl IntoIterator<Item = &'a ImportedStr>,
    sep: Option<u8>,
    out: &mut ShortCStr,
    origin: &mut Origin,
) -> Result<(), Report<ResolveError>> {
    let before = out.len();
    out.push(&join(positional, sep)?);
    origin.record(before, out.len());
    Ok(())
}
