// mutants: -C --lib -C --test -C colon -C --test -C unset_expand -C --test -C positional -C --test -C arith -C --test -C quotes -- -E 'test(/^substitute::/) | binary(colon) | binary(unset_expand) | binary(positional) | binary(arith) | binary(quotes)'

//! The digit arm of the resolve layer (task #439 split, to keep [`super`] under
//! the 90-LoC cap): `$N` from its **one** digit. The index map, `$0` and the
//! nounset rule live in `positional_value`, shared with the braced path, so the
//! two forms agree on the *lookup*; they differ on the *collection*, which is
//! bash's rule (task #762).

use error_stack::{Report, ResultExt};

use crate::error::resolve::ResolveError;
use crate::state::ShellState;
use sys::ShortCStr;

/// Expand `$N` from `first_digit` **alone**: POSIX and bash read an unbraced
/// positional as `$1`..`$9` and nothing else, so `$10` is `${1}0` and `$01` is
/// `${0}1`. The bytes after the first digit stay in the stream and the word loop
/// copies them as literals — the mechanism `$1a` already uses. The **braced**
/// `${10}` keeps its whole brace body as the index and never reaches this arm.
///
/// The caller's region cap (`dollar::region_ends_at_dollar`, run before the
/// trigger byte is consumed) therefore only decides whether the arm fires at
/// all: a region that ends at the `$` writes the literal `$` and consumes
/// nothing, so `"$"12` stays `$12`.
pub(in crate::substitute) fn resolve_positional_index(
    first_digit: u8,
    state: &ShellState,
    out: &mut ShortCStr,
) -> Result<(), Report<ResolveError>> {
    let mut num = ShortCStr::new();
    num.push_byte(first_digit)
        .change_context(ResolveError::Never)?;
    let nounset = state.option_on(crate::options::NOUNSET);
    if let Some(value) = state.positional_value(&num, nounset)? {
        out.push(&value);
    }
    Ok(())
}
