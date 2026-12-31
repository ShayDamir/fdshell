// mutants: --include-test fdshell --include-test positional

use alloc::vec;
use alloc::vec::Vec;
use error_stack::{Report, ResultExt};
use sys::ImportedStr;
use sys::ShortCStr;
use sys::fork_cell::ForkCell;

use crate::error::resolve::ResolveError;
use crate::mask::{MaskBit, region_len};
use crate::state::ShellState;

use super::borrow_state;
use super::origin::Origin;
use super::split::split_word;

mod joined;

/// Is `word` exactly `$@` / `$*` or its braced `${@}` / `${*}` spelling,
/// returning `is_star` — the `fields.rs` fast-path detector (task #854), the
/// twin of `array_fields/fields_word.rs::whole_word`. The bare spelling keeps
/// the region guard (`region_len(mask, 0) >= 2`: a `$` whose region ends at
/// the `$`, as in `"$"@`, starts no reference and falls through to the loop);
/// the braced spelling requires the whole word inside one quote region, so a
/// region break inside `${…}` falls through too. No other content qualifies —
/// `${#@}`, `${!@}`, `${@#pat}` and `${@[@]}` are not whole-word positionals.
pub(super) fn whole_word(word: &ShortCStr, mask: &[MaskBit]) -> Option<bool> {
    if word.eq_bytes(b"$@") || word.eq_bytes(b"$*") {
        return (region_len(mask, 0) >= 2).then_some(word.eq_bytes(b"$*"));
    }
    if region_len(mask, 0) < word.len() {
        return None;
    }
    let content = word.strip_prefix(b"${")?.strip_suffix(b"}")?;
    if content.eq_bytes(b"@") {
        Some(false)
    } else if content.eq_bytes(b"*") {
        Some(true)
    } else {
        None
    }
}

/// Expands a word that is exactly `$@` or `$*` (unlike `$var`, the two differ).
///
/// `"$@"` yields one word per positional; `"$*"` yields one word joined by the
/// first IFS byte (nothing if IFS is empty). Unquoted, each positional is
/// word-split on IFS separately, so a custom IFS cannot leave injected
/// separators behind. Each result word comes back with the per-byte quote
/// mask (all quoted for a quoted expansion, all unquoted otherwise) so
/// later pattern detection can skip quoted bytes.
///
/// This whole-word path and the embedded `$@`/`$*` arm
/// (`dollar/at_star.rs`, task #222) must agree on the per-positional
/// semantics — a positional's own split, empty ones vanishing unquoted —
/// and both spellings are pinned side by side in `tests/positional.rs`.
/// Here each positional's text *is* the expansion, so the splitter gets
/// `Origin::all` (every byte splittable) and no boundaries — except when
/// `IFS` holds no whitespace byte, where `joined` splits one
/// boundary-carrying pass so a non-final empty positional keeps its field
/// (task #906).
///
/// Empty-deque contract, load-bearing for `substitute_args`' word count
/// (task #219): `fq` + `$@` returns **no words at all** — bash's `"$@"` *is*
/// the positional word list, so an empty deque is no word, and the caller
/// must not synthesize one; `fq` + `$*` returns its single joined word, empty
/// (so one word) when there are none; unquoted, an empty positional
/// contributes nothing.
pub(super) fn expand_positional_word(
    is_star: bool,
    fq: bool,
    cell: &ForkCell<ShellState>,
) -> Result<Vec<(ShortCStr, Vec<MaskBit>)>, Report<ResolveError>> {
    let state = borrow_state(cell)?;
    if fq && is_star {
        let sep = state.ifs.first_byte();
        let word = join(&state.positional, sep)?;
        let mask = vec![MaskBit::Quoted; word.len()];
        return Ok(vec![(word, mask)]);
    }
    if !fq && let Some(fields) = joined::split(&state.positional, &state.ifs)? {
        return Ok(fields);
    }
    let mut out = Vec::new();
    for p in &state.positional {
        if fq {
            out.push((p.value.clone(), vec![MaskBit::Quoted; p.value.len()]));
        } else {
            for (field, mask) in split_word(&p.value, &[], &state.ifs, &Origin::all(p.value.len()))?
            {
                out.push((field, vec![MaskBit::Unquoted; mask.len()]));
            }
        }
    }
    Ok(out)
}

/// Joins positional parameters with the first IFS byte, or a space if IFS is
/// empty; used for `$@`/`$*` embedded in a larger unquoted word.
pub(super) fn positional_join<'a>(
    positional: impl IntoIterator<Item = &'a ImportedStr>,
    ifs: &ShortCStr,
) -> Result<ShortCStr, Report<ResolveError>> {
    let sep = ifs.first_byte().unwrap_or(b' ');
    join(positional, Some(sep))
}

pub(super) fn join<'a>(
    positional: impl IntoIterator<Item = &'a ImportedStr>,
    sep: Option<u8>,
) -> Result<ShortCStr, Report<ResolveError>> {
    let mut out = ShortCStr::new();
    for (j, p) in positional.into_iter().enumerate() {
        if j > 0
            && let Some(b) = sep
        {
            out.push_byte(b).change_context(ResolveError::NulByte)?;
        }
        out.push(p);
    }
    Ok(out)
}
