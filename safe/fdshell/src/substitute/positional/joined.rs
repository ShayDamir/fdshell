// mutants: --include-test fdshell --include-test positional

//! The unquoted whole-word `$@` split when `IFS` has no whitespace byte
//! (task #906): one `split_word` pass over the positionals joined without a
//! separator, with an unquoted boundary at each positional after the first.
//! The boundary flush in `split_word` then re-materialises a non-final empty
//! (or delimiter-trailing) positional — `IFS=,; set -- "" a; set -- $@` is
//! two words — while a whitespace `IFS` keeps the per-positional split in
//! `expand_positional_word`, where an empty positional vanishes. An empty
//! `IFS` disables splitting altogether, so it also stays per-positional.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::{ImportedStr, ShortCStr};

use crate::error::resolve::ResolveError;
use crate::mask::MaskBit;
use crate::substitute::dollar::at_star::emit::adjacent;
use crate::substitute::origin::Origin;
use crate::substitute::split::split_word;

/// One split result: a field with its per-byte quote mask.
pub(super) type Fields = Vec<(ShortCStr, Vec<MaskBit>)>;

/// Split `positional` in one boundary-carrying pass when `IFS` is non-empty
/// and holds no whitespace byte; `None` leaves the caller's per-positional
/// split in charge.
pub(super) fn split(
    positional: &VecDeque<ImportedStr>,
    ifs: &ShortCStr,
) -> Result<Option<Fields>, Report<ResolveError>> {
    let bytes = ifs.as_bytes().change_context(ResolveError::RefNotFound)?;
    if bytes.is_empty() || bytes.iter().any(|&b| matches!(b, b' ' | b'\t' | b'\n')) {
        return Ok(None);
    }
    let mut word = ShortCStr::new();
    let mut origin = Origin::new();
    adjacent(positional.iter(), &mut word, &mut origin, false);
    let fields = split_word(&word, &[], ifs, &origin)?;
    Ok(Some(
        fields
            .into_iter()
            .map(|(field, mask)| (field, vec![MaskBit::Unquoted; mask.len()]))
            .collect(),
    ))
}
